//! A plugin's own files and backend in the app, on the app's port: its UI
//! files (`/api/v1/plugins/{id}/ui/...`, from the plugin's `/v1/ui/...`), its
//! documentation (`/api/v1/plugins/{id}/docs/...`, from `/v1/docs/...`) and
//! its UI's calls to its backend (`/api/v1/plugins/{id}/app/...`, to the
//! plugin's `/v1/app/...` for the signed-in user, with their grant).

use std::sync::Arc;

use axum::{
    Json,
    body::Bytes,
    extract::{Path, RawQuery, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
};

use crate::{
    api::{AppState, error},
    auth::User,
    media::Who,
    registry::Plugin,
    users::{Can, ToBrowse},
};

/// The types a plugin's UI files may be served as; anything else goes out
/// as `application/octet-stream`. Its scripts go out as text (`SCRIPT_TYPES`).
const UI_TYPES: &[&str] = &[
    "application/wasm",
    "text/css",
    "application/json",
    "text/plain",
    "image/svg+xml",
    "image/png",
    "image/jpeg",
    "image/webp",
];

/// A plugin's scripts, served as `text/plain` (with `nosniff`) so the
/// browser never runs one from its URL: `script-src 'self'` would otherwise
/// cover every plugin's code, so one HTML injection ran it as the app. The
/// shell imports a module from its text, by a `blob:` URL.
const SCRIPT_TYPES: &[&str] = &["text/javascript", "application/javascript"];

/// Every file a plugin serves through the app: opened on its own (an SVG is
/// a document), it runs no script and has no origin of its own to reach the
/// app's. Loading it as an image, module or stylesheet is unaffected.
const FILE_POLICY: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src data:; sandbox";

/// The types a plugin's documentation files may be served as; anything else
/// goes out as `application/octet-stream`.
const DOC_TYPES: &[&str] = &["text/markdown", "text/plain", "image/svg+xml", "image/png", "image/jpeg", "image/webp"];

/// A plugin's files of one kind: under `/v1/{area}/`, served as one of
/// `allowed` types.
#[derive(Clone, Copy)]
pub(crate) struct Files {
    area: &'static str,
    kind: &'static str,
    allowed: &'static [&'static str],
}

pub(crate) const UI: Files = Files { area: "ui", kind: "UI", allowed: UI_TYPES };
pub(crate) const DOCS: Files = Files { area: "docs", kind: "doc", allowed: DOC_TYPES };

/// The plugin's URL for `/v1/{area}/{path}`, segment by segment, refusing
/// `.`, `..` and empty segments.
pub(crate) fn plugin_url(p: &Plugin, area: &str, path: &str, query: Option<&str>) -> Option<String> {
    let segments: Vec<&str> = path.split('/').collect();
    if segments.iter().any(|s| s.is_empty() || *s == "." || *s == "..") {
        return None;
    }
    let mut url = reqwest::Url::parse(&p.url).ok()?;
    url.path_segments_mut().ok()?.pop_if_empty().extend(["v1", area]).extend(&segments);
    url.set_query(query);
    Some(url.into())
}

fn live(s: &AppState, plugin: &str) -> Option<Arc<Plugin>> {
    s.registry.find(plugin)
}

/// The type (its essence, lower case) of a file `plugin` answered, and the
/// file; or the answer for none: 404 for a `missing` one, 502 for another
/// failure, with why.
#[allow(clippy::result_large_err)]
pub(crate) async fn file_type(
    plugin: &str,
    r: reqwest::Response,
    missing: &str,
) -> Result<(String, reqwest::Response), Response> {
    if r.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(error(StatusCode::NOT_FOUND, format!("{plugin} has no {missing}")));
    }
    if !r.status().is_success() {
        return Err(error(StatusCode::BAD_GATEWAY, format!("{plugin}: {}", crate::body::refusal(r).await)));
    }
    let declared = r.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or_default();
    Ok((declared.split(';').next().unwrap_or_default().trim().to_ascii_lowercase(), r))
}

impl Files {
    /// `r`, `from`'s answer for the file `path`, as the app serves one: of
    /// one of these types, with its tag, or its 304 passed on.
    pub(crate) async fn answer(&self, from: &str, path: &str, r: reqwest::Response) -> Response {
        let etag = r.headers().get(header::ETAG).cloned();
        let tagged = |mut answer: Response| {
            if let Some(etag) = etag {
                answer.headers_mut().insert(header::ETAG, etag);
            }
            answer
        };
        if r.status() == reqwest::StatusCode::NOT_MODIFIED {
            let kept = [(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"))];
            return tagged((StatusCode::NOT_MODIFIED, kept).into_response());
        }
        let (content_type, r) = match file_type(from, r, &format!("{} file {path}", self.kind)).await {
            Ok((essence, r)) => (self.served_as(essence), r),
            Err(refused) => return refused,
        };
        let body = match crate::body::read(r, crate::body::PLUGIN_FILE_MAX).await {
            Ok(body) => body,
            Err(e) => return error(StatusCode::BAD_GATEWAY, format!("{from}: {e}")),
        };
        let mut response = (
            [
                (header::CONTENT_TYPE, HeaderValue::from_str(&content_type).expect("an allowed type")),
                (header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")),
                (header::CACHE_CONTROL, HeaderValue::from_static("no-cache")),
                (header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(FILE_POLICY)),
            ],
            body,
        )
            .into_response();
        if content_type == "image/svg+xml" {
            response.headers_mut().insert(header::CONTENT_DISPOSITION, HeaderValue::from_static("attachment"));
        }
        tagged(response)
    }

    /// The type a file declared as `essence` goes out as.
    fn served_as(&self, essence: String) -> String {
        let allowed = self.allowed;
        if essence == "text/css" && allowed.contains(&"text/css") {
            "text/css; charset=utf-8".into()
        } else if (essence == "text/plain" || SCRIPT_TYPES.contains(&essence.as_str()))
            && allowed.contains(&"text/plain")
        {
            "text/plain; charset=utf-8".into()
        } else if allowed.contains(&essence.as_str()) {
            essence
        } else {
            "application/octet-stream".into()
        }
    }
}

/// A file the plugin serves in `files` at `path`, as one of its types,
/// with its tag; the browser's kept copy (`asked`'s `If-None-Match`) is
/// asked of the plugin, and its 304 passed on.
async fn proxy_file(user: &User, s: &AppState, p: &Plugin, files: &Files, path: &str, asked: &HeaderMap) -> Response {
    let plugin = &p.manifest.id;
    let Some(url) = plugin_url(p, files.area, path, None) else {
        return error(StatusCode::BAD_REQUEST, format!("a {} path has no empty, . or .. segments", files.kind));
    };
    let who = Who { http: s.registry.http(), user, grants: &s.grants };
    let mut req = who.request_to(reqwest::Method::GET, p, &url);
    if let Some(kept) = asked.get(header::IF_NONE_MATCH) {
        req = req.header(header::IF_NONE_MATCH, kept);
    }
    match req.send().await {
        Ok(r) => files.answer(plugin, path, r).await,
        Err(e) => crate::api::unanswered(plugin, e),
    }
}

pub(crate) async fn serve_ui_file(user: &User, s: &AppState, plugin: &str, path: &str, asked: &HeaderMap) -> Response {
    let Some(p) = live(s, plugin) else {
        return error(StatusCode::NOT_FOUND, format!("no plugin {plugin}"));
    };
    proxy_file(user, s, &p, &UI, path, asked).await
}

/// One of a plugin's UI files.
pub async fn ui_file(
    Can(user, _): Can<ToBrowse>,
    State(s): State<AppState>,
    Path((plugin, path)): Path<(String, String)>,
    asked: HeaderMap,
) -> Response {
    serve_ui_file(&user, &s, &plugin, &path, &asked).await
}

/// One of a plugin's documentation files.
pub async fn doc_file(
    Can(user, _): Can<ToBrowse>,
    State(s): State<AppState>,
    Path((plugin, path)): Path<(String, String)>,
    asked: HeaderMap,
) -> Response {
    let Some(p) = live(&s, &plugin) else {
        return error(StatusCode::NOT_FOUND, format!("no plugin {plugin}"));
    };
    if let Some(need) = doc_needs(&p.manifest.docs, &path)
        && !user.may(need)
    {
        return error(StatusCode::FORBIDDEN, format!("you may not read {plugin}'s doc {path}"));
    }
    proxy_file(&user, &s, &p, &DOCS, &path, &asked).await
}

/// The permission reading doc `path` needs: any a doc it may name needs,
/// however it's spelled as a plugin might find its file: in any case
/// (Unicode's too), with `\` for `/`, a segment's trailing dots or spaces
/// dropped, or one of a file's NTFS streams (`name:stream`).
fn doc_needs<'a>(docs: &'a [palantarr_sdk::Doc], path: &str) -> Option<&'a str> {
    let key = |p: &str| -> Vec<String> {
        p.split(['/', '\\'])
            .map(|seg| seg.split(':').next().unwrap_or_default().trim_end_matches(['.', ' ']).to_lowercase())
            .collect()
    };
    let asked = key(path);
    docs.iter().filter(|d| key(&d.path) == asked).find_map(|d| d.needs.as_deref())
}

/// Read-only GET call to a plugin's `/v1/app/{path}` backend (used by public
/// anonymous frontends; mutations are never forwarded).
pub(crate) async fn serve_app_get(
    user: &User,
    s: &AppState,
    plugin: &str,
    path: &str,
    query: Option<&str>,
) -> Response {
    let Some(p) = live(s, plugin) else {
        return error(StatusCode::NOT_FOUND, format!("no plugin {plugin}"));
    };
    let Some(url) = plugin_url(&p, "app", path, query) else {
        return error(StatusCode::BAD_REQUEST, "an app path has no empty, . or .. segments");
    };
    let who = Who { http: s.registry.http(), user, grants: &s.grants };
    let r = match who.request_to(reqwest::Method::GET, &p, &url).send().await {
        Ok(r) => r,
        Err(e) => return crate::api::unanswered(plugin, e),
    };
    let status = StatusCode::from_u16(r.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    match crate::body::json::<serde_json::Value>(r, crate::body::PLUGIN_ANSWER_MAX).await {
        Ok(v) => (status, Json(v)).into_response(),
        Err(_) => error(StatusCode::BAD_GATEWAY, format!("{plugin}: HTTP {status}, not JSON")),
    }
}

/// A call from the plugin's UI to its backend, for the signed-in user. One
/// that isn't only a read may change what the plugin holds (a title
/// corrected): nothing it answered before is kept.
pub async fn app(
    Can(user, _): Can<ToBrowse>,
    State(s): State<AppState>,
    method: Method,
    Path((plugin, path)): Path<(String, String)>,
    RawQuery(query): RawQuery,
    body: Bytes,
) -> Response {
    let Some(p) = live(&s, &plugin) else {
        return error(StatusCode::NOT_FOUND, format!("no plugin {plugin}"));
    };
    let Some(url) = plugin_url(&p, "app", &path, query.as_deref()) else {
        return error(StatusCode::BAD_REQUEST, "an app path has no empty, . or .. segments");
    };
    let who = Who { http: s.registry.http(), user: &user, grants: &s.grants };
    let reads = method.is_safe();
    let mut req = who.request_to(method, &p, &url);
    if !body.is_empty() {
        req = req.header(header::CONTENT_TYPE, "application/json").body(body);
    }
    let r = match req.send().await {
        Ok(r) => r,
        Err(e) => return crate::api::unanswered(&plugin, e),
    };
    let status = StatusCode::from_u16(r.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    if !reads && status.is_success() {
        s.changed(&plugin);
    }
    match crate::body::json::<serde_json::Value>(r, crate::body::PLUGIN_ANSWER_MAX).await {
        // The plugin's answer, and its status: its own errors are the UI's to show.
        Ok(v) => (status, Json(v)).into_response(),
        Err(_) => error(StatusCode::BAD_GATEWAY, format!("{plugin}: HTTP {status}, not JSON")),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use palantarr_sdk::Manifest;

    use super::*;

    #[test]
    fn a_gated_doc_is_gated_however_its_path_is_spelled() {
        let doc = |path: &str, needs: Option<&str>| palantarr_sdk::Doc {
            path: path.into(),
            needs: needs.map(str::to_owned),
            ..palantarr_sdk::Doc::operating("D", "d")
        };
        let docs = [doc("README.md", None), doc("admin/Kernel.md", Some("manage_plugins"))];
        // As a plugin may find its files: in any case, Unicode's too (the
        // Kelvin sign is a k), `\` for `/`, a trailing dot or space, or a
        // file's NTFS stream.
        for asked in [
            "admin/Kernel.md",
            "admin/kernel.md",
            "ADMIN/KERNEL.MD",
            "admin/\u{212a}ernel.md",
            "admin\\kernel.md",
            "admin/kernel.md.",
            "admin/kernel.md ",
            "admin./kernel.md",
            "admin/kernel.md::$DATA",
        ] {
            assert_eq!(doc_needs(&docs, asked), Some("manage_plugins"), "{asked}");
        }
        assert_eq!(doc_needs(&docs, "readme.md"), None);
        assert_eq!(doc_needs(&docs, "admin/other.md"), None);
    }

    #[test]
    fn plugin_paths_are_encoded_and_never_climb_out() {
        let p = Plugin {
            url: "http://plugin:8080".into(),
            manifest: Manifest::default(),
            last_seen: Instant::now(),
            key: String::new(),
            settings: Default::default(),
            install: None,
        };
        assert_eq!(plugin_url(&p, "ui", "a b/c.js", None).as_deref(), Some("http://plugin:8080/v1/ui/a%20b/c.js"));
        assert_eq!(plugin_url(&p, "app", "x", Some("q=1")).as_deref(), Some("http://plugin:8080/v1/app/x?q=1"));
        for bad in ["../x.js", "a/../../x", "./x", "a//b", ""] {
            assert!(plugin_url(&p, "ui", bad, None).is_none(), "{bad}");
        }
    }
}
