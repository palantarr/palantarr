//! What a frontend's users reach of the API: enforced on every UI route for
//! who is locked to one, or asks through one ([`FRONTEND_HEADER`]).

use std::collections::BTreeSet;

use axum::{
    extract::{FromRequestParts, Request, State},
    http::{HeaderMap, StatusCode},
    middleware::Next,
    response::Response,
};
use palantarr_api::CustomFrontend;
use palantarr_sdk::{FRONTEND_HEADER, Manifest, service};

use super::{frontend_has_plugin, locked_frontend_for, open_to, theme_plugin_ids};
use crate::{
    api::{AppState, error},
    auth::User,
};

/// The frontend a request says it's asked through.
pub(super) fn asked_through(headers: &HeaderMap) -> Option<String> {
    let slug = headers.get(FRONTEND_HEADER)?.to_str().ok()?.trim();
    (!slug.is_empty()).then(|| slug.to_ascii_lowercase())
}

/// Normalizes `/api/media/v1/...` to `/api/v1/...` so locked-in frontends
/// enforce the same scope on the public media API as on the UI API.
fn normalized_api_path(path: &str) -> Option<String> {
    if path.starts_with("/api/v1/") {
        Some(path.to_owned())
    } else {
        path.strip_prefix("/api/media/v1/").map(|rest| format!("/api/v1/{rest}"))
    }
}

/// `/api/v1/frontends/{slug}` and its bootstrap: each checks who may open it.
fn is_a_frontends_own(path: &str) -> bool {
    path.strip_prefix("/api/v1/frontends/")
        .is_some_and(|rest| rest.strip_suffix("/bootstrap").unwrap_or(rest).split('/').count() == 1 && rest != "locks")
}

/// What a frontend doesn't narrow: what everyone reads to start, their own
/// documents, and what narrows its own answer.
fn is_scope_exempt(path: &str) -> bool {
    matches!(
        path,
        "/healthz"
            | "/api/v1/health"
            | "/api/v1/openapi.json"
            | "/api/v1/me"
            | "/api/v1/branding"
            | "/api/v1/branding/logo"
            | "/api/v1/media-types"
            | "/api/v1/settings"
            | "/api/v1/client-error"
            | "/api/v1/events"
            // The user's own, or answered with the frontend's part alone.
            | "/api/v1/requested"
            | "/api/v1/plugins"
            | "/api/v1/contributions"
            | "/api/v1/kept"
            | "/api/v1/my-data"
            | "/api/v1/followed"
            | "/api/v1/modules"
    ) || is_a_frontends_own(path)
        || ["public/", "asset-grants/", "session-grants/", "kept/", "my-data/", "sync/", "followed/", "modules/"]
            .iter()
            .any(|own| path.strip_prefix("/api/v1/").is_some_and(|rest| rest.starts_with(own)))
}

/// What the server knows of a frontend's plugins, to say what's in its scope.
#[derive(Debug, Default)]
pub(super) struct Scope {
    /// The merged endpoints its screens say they read (`View::reads`).
    pub reads: BTreeSet<String>,
    /// The plugins with a theme.
    pub themes: BTreeSet<String>,
    /// The plugins with a viewer: what opens an item of the library.
    pub viewers: BTreeSet<String>,
}

impl Scope {
    /// Of `fe`, by the plugins here and, on a device, those of the server
    /// `user` follows.
    pub async fn of(s: &AppState, user: &User, fe: &CustomFrontend) -> Scope {
        let theirs = crate::followed::plugins(s, user).await;
        let live = s.registry.live();
        let all = live.iter().map(|p| &p.manifest).chain(theirs.iter().map(|p| &p.manifest));
        let mut scope = Scope { themes: theme_plugin_ids(s), ..Scope::default() };
        for m in all {
            let shown = m.views.iter().filter(|v| fe.views.iter().any(|r| r.plugin == m.id && r.view == v.id));
            scope.reads.extend(shown.flat_map(|v| v.reads.iter().cloned()));
            if !m.viewers.is_empty() {
                scope.viewers.insert(m.id.clone());
            }
        }
        scope
    }

    pub fn reads(&self, what: &str) -> bool {
        self.reads.contains(what)
    }

    /// Whether a plugin's screens and files are in it: the frontend's own,
    /// and, with a screen of the library, one that opens an item.
    fn has_ui(&self, fe: &CustomFrontend, plugin: &str) -> bool {
        frontend_has_plugin(fe, plugin) || (self.reads("library") && self.viewers.contains(plugin))
    }

    /// Whether the plugin of `m` is listed in `fe`: its own, one with a
    /// theme, and, with a screen of the library, one an item comes from or
    /// opens in.
    pub fn lists(&self, fe: &CustomFrontend, m: &Manifest) -> bool {
        self.has_ui(fe, &m.id)
            || self.themes.contains(&m.id)
            || (self.reads("library") && (m.offers(service::LIBRARY) || m.offers(service::ASSETS)))
    }
}

fn path_allowed_in_frontend(path: &str, fe: &CustomFrontend, scope: &Scope) -> bool {
    let Some(rest) = path.strip_prefix("/api/v1/") else { return false };
    let (area, rest) = rest.split_once('/').map_or((rest, None), |(area, rest)| (area, Some(rest)));
    match (area, rest) {
        ("search", None) => fe.allow_search || scope.reads("search"),
        ("library", Some("summary" | "page")) | ("progress", Some(_)) | ("tags", _) => scope.reads("library"),
        ("calendar", None) => scope.reads("calendar"),
        ("datasets", _) | ("reports", Some("templates")) => scope.reads("datasets"),
        ("viewers" | "downloads" | "fills" | "plugins", Some(rest)) => {
            rest.split_once('/').is_some_and(|(plugin, rest)| plugins_path_allowed((area, plugin, rest), fe, scope))
        }
        _ => false,
    }
}

/// Whether `/api/v1/{area}/{plugin}/{rest}` is in the frontend.
fn plugins_path_allowed((area, plugin, rest): (&str, &str, &str), fe: &CustomFrontend, scope: &Scope) -> bool {
    match area {
        "fills" => frontend_has_plugin(fe, plugin) || fe.widgets.iter().any(|w| w.plugin == plugin && w.widget == rest),
        "plugins" => match rest.split_once('/') {
            Some(("images", _)) => true,
            Some(("ui", file)) => scope.has_ui(fe, plugin) || (file.ends_with(".css") && scope.themes.contains(plugin)),
            Some(("app" | "docs", _)) => scope.has_ui(fe, plugin),
            _ => false,
        },
        _ => frontend_has_plugin(fe, plugin) || scope.reads("library"),
    }
}

/// Enforces custom frontend scope on UI API routes whenever the caller is
/// locked to a frontend (via group lock-in) or sends `X-Palantarr-Frontend`.
pub async fn scope_middleware(State(s): State<AppState>, req: Request, next: Next) -> Response {
    let Some(path) = normalized_api_path(req.uri().path()) else {
        return next.run(req).await;
    };
    if is_scope_exempt(&path) {
        return next.run(req).await;
    }

    let header_slug = asked_through(req.headers());
    let (mut parts, body) = req.into_parts();
    let user = match User::from_request_parts(&mut parts, &s).await {
        Ok(u) => u,
        Err(_) => {
            // Unauthenticated requests are handled by the route's own extractor.
            return next.run(Request::from_parts(parts, body)).await;
        }
    };
    let req = Request::from_parts(parts, body);

    let locked = match locked_frontend_for(&s, &user).await {
        Ok(locked) => locked,
        Err(refused) => return refused,
    };
    let active_slug = match (locked, header_slug) {
        (Some(lock), _) => Some(lock),
        (None, Some(hdr)) => Some(hdr),
        (None, None) => None,
    };
    let Some(slug) = active_slug else {
        return next.run(req).await;
    };

    let fe =
        match open_to(&s, &user, &slug, || error(StatusCode::FORBIDDEN, format!("frontend {slug:?} is not available")))
            .await
        {
            Ok(fe) => fe,
            Err(r) => return r,
        };

    let scope = Scope::of(&s, &user, &fe).await;
    if !path_allowed_in_frontend(&path, &fe, &scope) {
        return error(StatusCode::FORBIDDEN, format!("not permitted in frontend {slug:?}"));
    }

    next.run(req).await
}

#[cfg(test)]
mod tests {
    use super::{super::tests::a_frontend, *};

    fn set(of: &[&str]) -> BTreeSet<String> {
        of.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn a_frontend_reaches_its_own_plugins_and_what_its_screens_read() {
        let fe = a_frontend(false);
        let scope = |reads: &[&str]| Scope { reads: set(reads), themes: set(&["nord"]), viewers: set(&["pages"]) };
        let allowed = |path: &str, reads: &[&str]| path_allowed_in_frontend(path, &fe, &scope(reads));
        for (path, reads, want) in [
            ("/api/v1/search", &[][..], false),
            ("/api/v1/search", &["search"][..], true),
            ("/api/v1/library/page", &[], false),
            ("/api/v1/library/summary", &["library"], true),
            ("/api/v1/library/page", &["library"], true),
            ("/api/v1/library/other", &["library"], false),
            ("/api/v1/calendar", &[], false),
            ("/api/v1/calendar", &["calendar"], true),
            ("/api/v1/datasets", &[], false),
            ("/api/v1/datasets", &["datasets"], true),
            ("/api/v1/datasets/films", &["datasets"], true),
            ("/api/v1/reports/templates", &["datasets"], true),
            ("/api/v1/downloads/calendar/x", &[], true),
            ("/api/v1/downloads/stats/x", &[], true),
            ("/api/v1/downloads/other/x", &[], false),
            ("/api/v1/downloads/other/x", &["library"], true),
            ("/api/v1/tags", &[], false),
            ("/api/v1/tags/later", &["library"], true),
            ("/api/v1/plugins/pages/ui/open.js", &[], false),
            ("/api/v1/plugins/pages/ui/open.js", &["library"], true),
            ("/api/v1/plugins/pages/settings", &["library"], false),
            ("/api/v1/plugins/other/ui/open.js", &["library"], false),
            ("/api/v1/downloads/calendar", &[], false),
            ("/api/v1/fills/stats/count", &[], true),
            ("/api/v1/fills/calendar/anything", &[], true),
            ("/api/v1/fills/other/count", &[], false),
            ("/api/v1/fills/stats", &[], false),
            ("/api/v1/plugins/other/images/poster", &[], true),
            ("/api/v1/plugins/nord/ui/theme.css", &[], true),
            ("/api/v1/plugins/other/ui/theme.css", &[], false),
            ("/api/v1/plugins/nord/ui/theme.js", &[], false),
            ("/api/v1/plugins/calendar/app/today", &[], true),
            ("/api/v1/plugins/calendar/ui/main.js", &[], true),
            ("/api/v1/plugins/calendar/docs/README.md", &[], true),
            ("/api/v1/plugins/calendar/settings", &[], false),
            ("/api/v1/plugins/other/app/secret", &[], false),
            ("/api/v1/plugins/calendar", &[], false),
            ("/api/v1/users", &["library", "calendar", "search", "datasets"], false),
            ("/api/v1/doctor", &[], false),
        ] {
            assert_eq!(allowed(path, reads), want, "{path} reading {reads:?}");
        }
        let searching = a_frontend(true);
        assert!(path_allowed_in_frontend("/api/v1/search", &searching, &scope(&[])), "allow_search");
    }

    #[test]
    fn a_frontends_own_routes_are_its_definition_and_bootstrap_alone() {
        for (path, own) in [
            ("/api/v1/frontends/desk", true),
            ("/api/v1/frontends/desk/bootstrap", true),
            ("/api/v1/frontends", false),
            ("/api/v1/frontends/locks", false),
            ("/api/v1/frontends/premade/desk/one", false),
        ] {
            assert_eq!(is_scope_exempt(path), own, "{path}");
        }
        for path in ["/api/v1/users", "/api/v1/plugins/desk/settings", "/api/v1/doctor", "/api/v1/keptx"] {
            assert!(!is_scope_exempt(path), "{path}");
        }
    }
}
