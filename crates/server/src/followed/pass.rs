//! Passing a call for a plugin that isn't here on to the server followed,
//! as the user signed in there ([`pass_on`]). What's passed is a list
//! ([`ROUTES`]): a plugin's files, its screens' calls, its widgets,
//! datasets and viewers, and its items' files and progress. Anything else
//! of that server's stays there.
//!
//! Only the call goes: its path, query and JSON body, and the headers a
//! file is asked with. Never the browser's cookies, or who the login here
//! says is asking. And only the answer comes back, as this server would
//! give it: JSON as JSON, a plugin's file as [`crate::plugin_ui`] serves
//! one, a media file streamed as [`crate::downloads`] serves one. Never the
//! other server's headers, or the user's token there.

use std::{collections::HashMap, time::Duration};

use axum::{
    Json, RequestPartsExt,
    body::Body,
    extract::{FromRequestParts, MatchedPath, Path, Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, Uri, header, request::Parts},
    middleware::Next,
    response::{IntoResponse, Response},
};
use palantarr_api::{AssetGrantResponse, NeedsServer};
use palantarr_sdk::DOC_MAX_BYTES;
use serde_json::Value;

use super::{of, places, runs_here, screens::Seen};
use crate::{
    api::{AppState, ErrorSaid, error},
    auth::User,
    body::PLUGIN_ANSWER_MAX,
    downloads::GRANTS,
    follow::{Follow, NoAnswer},
    media_address::carries_media,
    offline::ItemKey,
    plugin_ui::{DOCS, Files, UI},
    users::Permission,
};

/// How long the server has to start answering for a media file.
const FILE_WAIT: Duration = Duration::from_secs(60);
/// Says whose a plugin's file is, by that server's address: the app runs a
/// plugin's code outside a frame only from this server.
const RUNS_ON: HeaderName = HeaderName::from_static("x-palantarr-runs-on");

/// What a route passed on answers, and which plugins it's passed on for.
#[derive(Clone, Copy)]
enum Passed {
    /// A plugin's own file, for one with a screen here.
    File(Files),
    /// A plugin's documentation.
    Doc,
    /// JSON, for a plugin with a screen here.
    Screen,
    /// JSON about a plugin's item, or what it holds.
    Data,
    /// JSON: where someone got to in an item, a kept one and one of a
    /// plugin taken from there too: kept here, and sent on (see
    /// [`super::places`]).
    Place,
    /// JSON: a grant to view one of an item's files.
    Grant,
    /// An item's file or files, to save.
    Media,
    /// The file a grant minted through here is for, to a viewer.
    Granted,
}

/// The routes passed on, as the router names them. Methods aren't said: a
/// route takes the ones it has.
const ROUTES: &[(&str, Passed)] = &[
    ("/api/v1/plugins/{plugin}/ui/{*path}", Passed::File(UI)),
    ("/api/v1/plugins/{plugin}/docs/{*path}", Passed::Doc),
    ("/api/v1/plugins/{plugin}/app/{*path}", Passed::Screen),
    ("/api/v1/fills/{plugin}/{id}", Passed::Screen),
    ("/api/v1/viewers/{plugin}/{viewer}/open", Passed::Screen),
    ("/api/v1/viewers/{plugin}/{viewer}/available", Passed::Screen),
    ("/api/v1/datasets/{plugin}/{id}", Passed::Data),
    ("/api/v1/progress/{plugin}/{media_type}/{item_id}", Passed::Place),
    ("/api/v1/downloads/{plugin}/{media_type}/{item_id}/assets", Passed::Data),
    ("/api/v1/downloads/{plugin}/{media_type}/{item_id}/grant/{*asset_id}", Passed::Grant),
    ("/api/v1/downloads/{plugin}/{media_type}/{item_id}/file/{*asset_id}", Passed::Media),
    ("/api/v1/downloads/{plugin}/{media_type}/{item_id}/bundle", Passed::Media),
    ("/api/v1/asset-grants/{token}", Passed::Granted),
    ("/api/v1/asset-grants/{token}/{*part}", Passed::Granted),
];

impl Passed {
    /// Whether it's passed on for `plugin`, as the server was last `seen`.
    fn takes(self, seen: &Seen, plugin: &str) -> bool {
        match self {
            Passed::File(_) | Passed::Screen => seen.draws(plugin),
            _ => seen.has(plugin),
        }
    }

    /// A media file: streamed, however long it takes while it keeps coming.
    fn streams(self) -> bool {
        matches!(self, Passed::Media | Passed::Granted)
    }

    /// The headers it's asked with, of the browser's.
    fn asked_with(self) -> &'static [HeaderName] {
        match self {
            Passed::File(_) | Passed::Doc => &[header::IF_NONE_MATCH],
            Passed::Media | Passed::Granted => &[header::RANGE, header::IF_RANGE],
            _ => &[],
        }
    }
}

/// Passes `req` on to the server followed when it's one of [`ROUTES`] for a
/// plugin that runs there and not here, asked by whom it's followed for;
/// anything else is this server's to answer.
pub(crate) async fn pass_on(State(s): State<AppState>, req: Request, next: Next) -> Response {
    let Some(f) = s.follows.clone() else { return next.run(req).await };
    let route = req.extensions().get::<MatchedPath>().map(|m| m.as_str().to_owned());
    let Some((_, passed)) = ROUTES.iter().find(|(at, _)| Some(*at) == route.as_deref()) else {
        return next.run(req).await;
    };
    let (mut parts, body) = req.into_parts();
    if !theirs(&s, &f, *passed, &mut parts).await {
        return next.run(Request::from_parts(parts, body)).await;
    }
    if matches!(passed, Passed::Place)
        && let Ok(Path((plugin, media_type, item_id))) = parts.extract::<Path<(String, String, String)>>().await
    {
        let of = ItemKey { plugin, media_type, item_id };
        return places::answer(&s, &f, &of, (&parts.method, &parts.uri), body).await;
    }
    forward(&f, *passed, &parts, body).await
}

/// Whether the call `parts` is the server's to answer.
async fn theirs(s: &AppState, f: &Follow, passed: Passed, parts: &mut Parts) -> bool {
    if parts.method == Method::OPTIONS {
        return false;
    }
    let Ok(Path(named)) = parts.extract::<Path<HashMap<String, String>>>().await else { return false };
    let named = |name: &str| named.get(name).map(String::as_str).unwrap_or_default();
    // A viewer's frame has no login: what it shows is the grant.
    if matches!(passed, Passed::Granted) {
        return f.screens().holds(named("token"));
    }
    let plugin = named("plugin");
    let kept = kept(f, plugin, named("media_type"), named("item_id"));
    let place = matches!(passed, Passed::Place);
    let here = if place { !kept && their_own(s, plugin).await } else { kept || runs_here(s, plugin) };
    if here {
        return false;
    }
    let Ok(user) = User::from_request_parts(parts, s).await else { return false };
    if of(s, &user).is_none() || !user.can(Permission::Browse) {
        return false;
    }
    (kept && place) || f.screens().seen(f).await.is_some_and(|seen| passed.takes(&seen, plugin))
}

/// Whether `plugin` is the user's own here, not taken from the server.
async fn their_own(s: &AppState, plugin: &str) -> bool {
    runs_here(s, plugin) && !s.host.followed().await.contains_key(plugin)
}

/// Whether the item is kept offline here, whole or not: its files are
/// this device's to answer for.
fn kept(f: &Follow, plugin: &str, media_type: &str, item_id: &str) -> bool {
    let is_it = |k: &palantarr_api::KeptItem| {
        k.kept_at.is_some() && k.plugin == plugin && k.media_type == media_type && k.item_id == item_id
    };
    !item_id.is_empty() && f.offline().is_some_and(|o| o.list().items.iter().any(is_it))
}

/// One of the server's merged views (`/api/v1/followed/...`), as it answers it.
pub(super) async fn view(f: &Follow, at: &Uri) -> Response {
    let at = path_of(at).replacen("/followed", "", 1);
    match f.ask(f.call(Method::GET, &at)).await {
        Ok(r) => json(f, &Method::GET, r).await,
        Err(e) => needs(f, &Method::GET, &e),
    }
}

pub(super) fn path_of(uri: &Uri) -> &str {
    uri.path_and_query().map_or(uri.path(), |at| at.as_str())
}

async fn forward(f: &Follow, passed: Passed, parts: &Parts, body: Body) -> Response {
    let Ok(body) = axum::body::to_bytes(body, DOC_MAX_BYTES).await else {
        return error(StatusCode::PAYLOAD_TOO_LARGE, format!("over {DOC_MAX_BYTES} bytes, or cut short"));
    };
    let at = path_of(&parts.uri);
    let mut req = if passed.streams() { f.call_for_file(at) } else { f.call(parts.method.clone(), at) };
    for name in passed.asked_with() {
        if let Some(value) = parts.headers.get(name) {
            req = req.header(name, value);
        }
    }
    if !body.is_empty() {
        req = req.header(header::CONTENT_TYPE, "application/json").body(body);
    }
    let asked = async {
        match at_media(f, passed, parts) {
            Some((url, headers)) => f.by_grant(&url, &headers).await,
            None => f.ask(req).await,
        }
    };
    let answer = if passed.streams() {
        tokio::time::timeout(FILE_WAIT, asked).await.unwrap_or_else(|_| Err(NoAnswer::late()))
    } else {
        asked.await
    };
    match answer {
        Ok(r) => answered(f, passed, parts, r).await,
        Err(e) => needs(f, &parts.method, &e),
    }
}

/// Where the call `parts` is spent, if it's a grant on the server's media
/// address, and the headers that go.
fn at_media(f: &Follow, passed: Passed, parts: &Parts) -> Option<(reqwest::Url, HeaderMap)> {
    let of = parts.uri.path().strip_prefix(GRANTS).filter(|_| matches!(passed, Passed::Granted))?;
    let (token, part) = of.split_once('/').unwrap_or((of, ""));
    let mut url = f.screens().spent_at(token)?;
    if !part.is_empty() {
        url.set_path(&format!("{GRANTS}{token}/{part}"));
    }
    url.set_query(parts.uri.query());
    let sent = |name: &HeaderName| Some((name.clone(), parts.headers.get(name)?.clone()));
    Some((url, passed.asked_with().iter().filter_map(sent).collect()))
}

/// The server's answer `r`, as this one gives it.
async fn answered(f: &Follow, passed: Passed, parts: &Parts, r: reqwest::Response) -> Response {
    let fine = r.status().is_success() || r.status() == StatusCode::NOT_MODIFIED;
    let name = parts.uri.path().rsplit('/').next().unwrap_or_default();
    match passed {
        Passed::File(files) if fine => {
            let mut file = files.answer(f.host(), name, r).await;
            if let Ok(server) = HeaderValue::from_str(&f.server) {
                file.headers_mut().insert(RUNS_ON, server);
            }
            file
        }
        Passed::Doc if fine => DOCS.answer(f.host(), name, r).await,
        Passed::Media if fine => media(r, false),
        Passed::Granted if fine => media(r, true),
        Passed::Media | Passed::Granted if r.status() == StatusCode::RANGE_NOT_SATISFIABLE => {
            let mut answer = StatusCode::RANGE_NOT_SATISFIABLE.into_response();
            copy(r.headers(), &mut answer, &[header::CONTENT_RANGE]);
            answer
        }
        Passed::Granted => {
            let mut refused = json(f, &parts.method, r).await;
            let any = HeaderValue::from_static("*");
            refused.headers_mut().insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, any);
            refused
        }
        Passed::Grant if fine => grant(f, parts, r).await,
        _ => json(f, &parts.method, r).await,
    }
}

/// A JSON answer, with its status: a refusal there is the user's to read. A
/// gateway's page in its place (the server is down behind it) is no answer.
pub(super) async fn json(f: &Follow, method: &Method, r: reqwest::Response) -> Response {
    let status = r.status();
    match crate::body::json::<Value>(r, PLUGIN_ANSWER_MAX).await {
        Ok(v) => (status, Json(v)).into_response(),
        Err(_) if matches!(status.as_u16(), 502..=504) => needs(f, method, &NoAnswer::gateway(status)),
        Err(e) => error(StatusCode::BAD_GATEWAY, format!("{}: HTTP {status}: {e}", f.host())),
    }
}

/// A grant minted there: noted, so what it's for is passed on when a
/// viewer spends it here, wherever it's spent there. One for its media
/// address, which can't be reached, is asked for by the server's own.
async fn grant(f: &Follow, parts: &Parts, r: reqwest::Response) -> Response {
    let mut minted = match read_grant(f, r).await {
        Ok(minted) => minted,
        Err(refused) => return refused,
    };
    if let Some(at) = &minted.at
        && let Err(unreached) = f.reaches(at).await
    {
        let path = path_of(&parts.uri);
        let again = f.call(Method::POST, path).query(&[("by", "app")]);
        minted = match f.ask(again).await {
            Ok(r) if r.status().is_success() => match read_grant(f, r).await {
                Ok(minted) => minted,
                Err(refused) => return refused,
            },
            Ok(r) => return json(f, &Method::GET, r).await,
            Err(e) => return needs(f, &Method::GET, &e),
        };
        if minted.at.is_some() {
            return needs(f, &Method::GET, &unreached);
        }
        tracing::warn!(error = %unreached.said(&f.server), "its media comes by the server's own address");
    }
    f.screens().granted(&minted.token, minted.at, Duration::from_secs(minted.expires_in));
    Json(AssetGrantResponse { url: format!("{GRANTS}{}", minted.token), expires_in: minted.expires_in }).into_response()
}

/// A file grant the server gave.
struct Minted {
    token: String,
    /// Where it's spent, if that's the server's media address.
    at: Option<reqwest::Url>,
    expires_in: u64,
}

#[allow(clippy::result_large_err)]
async fn read_grant(f: &Follow, r: reqwest::Response) -> Result<Minted, Response> {
    let granted = crate::body::json::<AssetGrantResponse>(r, crate::body::PLUGIN_ERROR_MAX)
        .await
        .map_err(|e| error(StatusCode::BAD_GATEWAY, format!("{}: {e}", f.host())))?;
    let at = reqwest::Url::parse(&granted.url).ok().filter(carries_media);
    let path = at.as_ref().map_or(granted.url.as_str(), reqwest::Url::path);
    match path.strip_prefix(GRANTS).filter(|t| !t.is_empty() && !t.contains('/')) {
        Some(token) => Ok(Minted { token: token.to_owned(), expires_in: granted.expires_in, at }),
        None => Err(error(StatusCode::BAD_GATEWAY, format!("{} granted something else than a file", f.host()))),
    }
}

/// A media file as it comes: for a viewer's frame (`inline`), or to save
/// under the name the server gave it.
fn media(r: reqwest::Response, inline: bool) -> Response {
    let (status, headers) = (r.status(), r.headers().clone());
    let said = |name: HeaderName| headers.get(name).and_then(|v| v.to_str().ok());
    let kind = said(header::CONTENT_TYPE).unwrap_or("application/octet-stream");
    let bytes = futures::stream::try_unfold(r, |mut r| async move {
        let chunk = crate::downloads::next_chunk(&mut r).await.map_err(std::io::Error::other)?;
        Ok::<_, std::io::Error>(chunk.map(|chunk| (chunk, r)))
    });
    let mut answer = crate::downloads::file_answer(status, kind, "download", inline)
        .body(Body::from_stream(crate::body::taken(bytes)))
        .unwrap_or_else(|_| StatusCode::BAD_GATEWAY.into_response());
    copy(&headers, &mut answer, &[header::CONTENT_LENGTH, header::CONTENT_RANGE, header::ETAG]);
    if !inline && said(header::CONTENT_DISPOSITION).is_some_and(|d| d.starts_with("attachment")) {
        copy(&headers, &mut answer, &[header::CONTENT_DISPOSITION]);
    }
    answer
}

/// `names` of `from`, on `answer`.
fn copy(from: &HeaderMap, answer: &mut Response, names: &[HeaderName]) {
    for name in names {
        if let Some(value) = from.get(name) {
            answer.headers_mut().insert(name.clone(), value.clone());
        }
    }
}

/// The answer when the server has none: this needs it, said for the user,
/// with whether what they sent went.
pub(super) fn needs(f: &Follow, method: &Method, e: &NoAnswer) -> Response {
    tracing::warn!(server = %f.server, %method, error = %e.said(&f.server), "not passed on");
    let host = f.host();
    let sends = *method != Method::GET;
    let words = match e {
        NoAnswer::Media { address, why } => {
            format!("{address}, where {host} has its media, can't be reached from here: {why}. Try again once it is")
        }
        NoAnswer::SignIn(_) if sends => {
            format!("{host} wants you to sign in again (Settings, This device), so nothing was sent")
        }
        NoAnswer::SignIn(_) => {
            format!(
                "{host} wants you to sign in again (Settings, This device). What's kept here still opens in what runs on this device"
            )
        }
        NoAnswer::Unreached { sent: true, .. } if sends => {
            format!(
                "{host} didn't answer, so this may or may not have gone through: check once it's back before sending it again"
            )
        }
        _ if sends => format!("{host} can't be reached, so nothing was sent: try again once it's back"),
        _ => format!(
            "{host} can't be reached, and this needs it. What's kept here still opens in what runs on this device"
        ),
    };
    let sign_in = matches!(e, NoAnswer::SignIn(_));
    let body = NeedsServer { error: words.clone(), needs_server: f.server.clone(), sign_in };
    let mut answer = (StatusCode::SERVICE_UNAVAILABLE, Json(body)).into_response();
    answer.extensions_mut().insert(ErrorSaid(words));
    answer
}
