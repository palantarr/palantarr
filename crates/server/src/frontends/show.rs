//! A frontend as it's opened: what it shows (`.../bootstrap`), its
//! definition for a device keeping a copy (`GET /api/v1/frontends/{slug}`),
//! and the routes of a public one.

use std::collections::BTreeMap;

use axum::{
    Json,
    extract::{Path, Query, RawQuery, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use palantarr_api::{CustomFrontend, FrontendBootstrap, LogoAnimation};
use palantarr_sdk::{Fill, FromPlugin};

use super::{Scope, frontend_has_plugin, load_stored, locked_frontend_for, open_to, theme_plugin_ids};
use crate::{
    api::{AppState, error},
    auth::User,
    branding,
    broker::Types,
    contributions::{self, Contributions, SHELL},
    users::{Can, ToBrowse},
};

/// `GET /api/v1/frontends/{slug}/bootstrap`: resolves permitted views, widgets,
/// fills, viewers, and branding/theme overrides for `user` on `slug`.
pub async fn bootstrap(Can(user, _): Can<ToBrowse>, State(s): State<AppState>, Path(slug): Path<String>) -> Response {
    let fe = match opened(&s, &user, &slug).await {
        Ok(fe) => fe,
        Err(r) => return r,
    };
    match build_bootstrap(&s, &user, fe, false).await {
        Ok(boot) => Json(boot).into_response(),
        Err(r) => r,
    }
}

/// `GET /api/v1/frontends/{slug}`: the frontend as it's defined, for a
/// device keeping a copy to open without the server; not whose it is.
pub async fn definition(Can(user, _): Can<ToBrowse>, State(s): State<AppState>, Path(slug): Path<String>) -> Response {
    match opened(&s, &user, &slug).await {
        Ok(fe) => Json(CustomFrontend { allowed_groups: vec![], ..fe }).into_response(),
        Err(r) => r,
    }
}

/// The frontend `slug`, when `user` may open it and isn't locked to another.
#[allow(clippy::result_large_err)]
async fn opened(s: &AppState, user: &User, slug: &str) -> Result<CustomFrontend, Response> {
    if let Some(locked) = locked_frontend_for(s, user).await?.filter(|locked| locked != slug) {
        return Err(error(StatusCode::FORBIDDEN, format!("your group is locked to frontend {locked:?}")));
    }
    open_to(s, user, slug, || error(StatusCode::NOT_FOUND, format!("no enabled frontend {slug}"))).await
}

/// Of `all` the plugins add, what `fe` shows: its screens, their plugins'
/// parts of an item's page and widgets, any theme, and, with a screen of
/// the library, what opens an item.
pub(super) fn shown_in(all: Contributions, fe: &CustomFrontend, scope: &Scope) -> Contributions {
    let mut c = all;
    let has = |plugin: &str| frontend_has_plugin(fe, plugin);
    c.views.retain(|v| fe.views.iter().any(|r| r.plugin == v.plugin && r.view == v.item.id));
    c.fills.retain(|f| {
        f.item.slot == "shell.theme" || (has(&f.plugin) && (f.item.is_for_an_item() || f.item.slot == "home.widget"))
    });
    c.viewers.retain(|_| scope.reads("library"));
    c.docs.retain(|d| has(&d.plugin));
    c.datasets.retain(|_| scope.reads("datasets"));
    c.reports.retain(|_| scope.reads("datasets"));
    c.sidebar_groups.clear();
    c.view_groups.clear();
    c
}

/// What `user` is shown of `all`: everything, unless they're locked to a frontend.
#[allow(clippy::result_large_err)]
pub(crate) async fn shown_to(s: &AppState, user: &User, all: Contributions) -> Result<Contributions, Response> {
    Ok(match super::locked_frontend(s, user).await? {
        Some(fe) => shown_in(all, &fe, &Scope::of(s, user, &fe).await),
        None => all,
    })
}

#[allow(clippy::result_large_err)]
async fn build_bootstrap(
    s: &AppState,
    user: &User,
    fe: CustomFrontend,
    is_public: bool,
) -> Result<FrontendBootstrap, Response> {
    let shown = shown_in(contributions::in_the_app(s, user).await, &fe, &Scope::of(s, user, &fe).await);
    let widgets: Vec<_> = fe
        .widgets
        .into_iter()
        .filter(|w| {
            let is =
                |f: &FromPlugin<Fill>| f.plugin == w.plugin && f.item.id == w.widget && f.item.slot == "home.widget";
            w.plugin == SHELL || shown.fills.iter().any(is)
        })
        .collect();

    let mut resolved_branding = branding::resolve_current(s).await.map_err(|e| {
        tracing::error!(error = %e, "branding read failed");
        error(StatusCode::INTERNAL_SERVER_ERROR, "storage failed: see the server log")
    })?;
    let mut theme = resolved_branding.default_theme.clone();
    if let Some(ov) = &fe.branding {
        if let Some(name) = ov.app_name.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
            resolved_branding.app_name = name.to_owned();
        }
        if let Some(logo) = ov.logo_url.as_deref().map(str::trim).filter(|v| !v.is_empty())
            && branding::validate_logo(logo).is_ok()
        {
            resolved_branding.has_custom_logo = true;
            resolved_branding.logo_url = Some(logo.to_owned());
            resolved_branding.logo_animation = LogoAnimation::Off;
        }
        if let Some(t) = ov.theme.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
            theme = Some(t.to_owned());
        }
    }

    Ok(FrontendBootstrap {
        slug: fe.slug,
        name: fe.name,
        description: fe.description,
        allow_search: if is_public { false } else { fe.allow_search },
        hide_sidebar: fe.hide_sidebar,
        large: fe.large,
        public: is_public,
        views: shown.views,
        widgets,
        fills: shown.fills,
        viewers: shown.viewers,
        in_app: shown.in_app,
        threads: shown.threads,
        branding: resolved_branding,
        theme,
    })
}

// ── Opt-in public anonymous routes (`/api/v1/public/frontends/{slug}/...`) ──
//
// Security contract (Principle 5):
// - Every handler below NEVER reads `X-Auth-Request-*` headers.
// - Every request executes strictly as `User::anonymous` (read-only `browse`,
//   group `anonymous`, zero settings/request/admin/download permissions).
// - Only custom frontends with `enabled && public` are reachable (else 404).
// - Only plugins/widgets declared by that frontend (plus theme CSS) are
//   reachable (else 403), and only GET requests are mounted.

/// Whoever opens the public frontend `fe`, shown its media types.
fn visitor(fe: &CustomFrontend) -> User {
    User::anonymous(Types::listed(&fe.media_types))
}

#[allow(clippy::result_large_err)]
async fn load_public_frontend(s: &AppState, slug: &str) -> Result<CustomFrontend, Response> {
    let stored = load_stored(&s.store).await?;
    stored
        .frontends
        .into_iter()
        .find(|f| f.slug == slug && f.enabled && f.public)
        .ok_or_else(|| error(StatusCode::NOT_FOUND, format!("no public frontend {slug}")))
}

/// `GET /api/v1/public/frontends/{slug}/bootstrap`
pub async fn public_bootstrap(State(s): State<AppState>, Path(slug): Path<String>) -> Response {
    let fe = match load_public_frontend(&s, &slug).await {
        Ok(f) => f,
        Err(r) => return r,
    };
    let anon = visitor(&fe);
    match build_bootstrap(&s, &anon, fe, true).await {
        Ok(boot) => Json(boot).into_response(),
        Err(r) => r,
    }
}

/// `GET /api/v1/public/frontends/{slug}/ui/{plugin}/{*path}`
pub async fn public_ui_file(
    State(s): State<AppState>,
    Path((slug, plugin, path)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Response {
    let fe = match load_public_frontend(&s, &slug).await {
        Ok(f) => f,
        Err(r) => return r,
    };
    let is_theme_css = path.ends_with(".css") && theme_plugin_ids(&s).contains(&plugin);
    if !frontend_has_plugin(&fe, &plugin) && !is_theme_css {
        return error(StatusCode::FORBIDDEN, format!("plugin {plugin:?} is not permitted in public frontend {slug:?}"));
    }
    let anon = visitor(&fe);
    crate::plugin_ui::serve_ui_file(&anon, &s, &plugin, &path, &headers).await
}

/// `GET /api/v1/public/frontends/{slug}/app/{plugin}/{*path}` (GET only)
pub async fn public_app(
    State(s): State<AppState>,
    Path((slug, plugin, path)): Path<(String, String, String)>,
    RawQuery(query): RawQuery,
) -> Response {
    let fe = match load_public_frontend(&s, &slug).await {
        Ok(f) => f,
        Err(r) => return r,
    };
    if !frontend_has_plugin(&fe, &plugin) {
        return error(StatusCode::FORBIDDEN, format!("plugin {plugin:?} is not permitted in public frontend {slug:?}"));
    }
    let anon = visitor(&fe);
    crate::plugin_ui::serve_app_get(&anon, &s, &plugin, &path, query.as_deref()).await
}

/// `GET /api/v1/public/frontends/{slug}/fills/{plugin}/{id}` (GET only)
pub async fn public_fill_data(
    State(s): State<AppState>,
    Path((slug, plugin, id)): Path<(String, String, String)>,
    Query(query): Query<BTreeMap<String, String>>,
) -> Response {
    let fe = match load_public_frontend(&s, &slug).await {
        Ok(f) => f,
        Err(r) => return r,
    };
    let allowed = fe.widgets.iter().any(|w| w.plugin == plugin && w.widget == id) || frontend_has_plugin(&fe, &plugin);
    if !allowed {
        return error(
            StatusCode::FORBIDDEN,
            format!("fill {plugin}:{id} is not permitted in public frontend {slug:?}"),
        );
    }
    let anon = visitor(&fe);
    crate::contributions::serve_fill_data(&anon, &s, &plugin, &id, &query).await
}
