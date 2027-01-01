//! The screens of the server followed, on the device following it: what its
//! plugins add to the app ([`screens`]), asked of that server as the user
//! signed in there ([`pass`]). The device's own server runs its user's
//! plugins and those of that server's that are for devices ([`modules`]).
//! The rest are that server's, and stay there: nothing of theirs is
//! installed, trusted or stored here but what they said they offer, kept to
//! be shown (saying they need their server) when it can't be reached.
//!
//! Whose they are is one rule, [`of`]: the user the device follows it for,
//! on the app's port. Never anyone anonymous, nor a plugin. A plugin known
//! to this device ([`runs_here`]) answers here, running or not: a page may
//! trust its code, so the server's never takes its place.
//!
//! What that server lets its user do is decided there, on every call. What
//! an admin does there (plugins and their settings, users, groups) isn't
//! passed on: its own page does that.

use axum::{
    Json, Router,
    extract::State,
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::get,
};
use palantarr_api::{CustomFrontend, FollowedServer};
use palantarr_sdk::{Failure, FromPlugin, MergedSearch, SearchResult, http::encode_component as enc};

use crate::{
    api::{AppState, Side, error},
    auth::{ANONYMOUS_USER, User},
    broker::Types,
    contributions::Contributions,
    follow::Follow,
    media::OfTypes,
    registry::PluginView,
    users::{Can, ToBrowse},
};

pub(crate) mod files;
pub(crate) mod history;
pub(crate) mod media;
mod modules;
mod pass;
pub(crate) mod passed;
mod places;
mod screens;
mod turns;

pub(crate) use modules::Modules;
pub(crate) use pass::pass_on;
pub(crate) use places::{Refusals, Sent, send, waits};
pub(crate) use screens::Screens;
pub use turns::{FOLLOW_EVERY, run};
pub(crate) use turns::{Soon, kept, said};

/// How long the merged search waits for the server's: what's here is shown
/// without it.
const SEARCH_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// The server followed, for `user`: only the one it's followed for, asking
/// through the app.
fn of<'s>(s: &'s AppState, user: &User) -> Option<&'s Follow> {
    let theirs = |f: &&Follow| s.side == Side::Ui && user.via.is_none() && user.id == f.owner;
    s.follows.as_ref().filter(theirs).filter(|_| user.id != ANONYMOUS_USER)
}

/// Whether `plugin` is this device's: it runs here, or did and wasn't
/// forgotten.
fn runs_here(s: &AppState, plugin: &str) -> bool {
    s.registry.find(plugin).is_some() || s.registry.recalled(plugin).is_some()
}

/// `here`, and what the plugins of the server followed add for `user`.
pub(crate) async fn with_theirs(s: &AppState, user: &User, here: Contributions) -> Contributions {
    let Some(f) = of(s, user) else { return here };
    match f.screens().seen(f).await {
        Some(seen) => here.and(&seen.contributions, |plugin| !runs_here(s, plugin)),
        None => here,
    }
}

/// The plugins of the server followed that don't run here, for `user`.
pub(crate) async fn plugins(s: &AppState, user: &User) -> Vec<PluginView> {
    let Some(f) = of(s, user) else { return vec![] };
    let Some(seen) = f.screens().seen(f).await else { return vec![] };
    let theirs = seen.plugins.iter().filter(|p| !runs_here(s, &p.manifest.id));
    theirs
        .map(|p| PluginView {
            url: None,
            manifest: p.manifest.clone(),
            last_seen_secs: 0,
            install: None,
            trust: None,
            unconfigured: p.unconfigured.clone(),
            off: seen.off(p, f.host()),
            switch: None,
            runs_on: Some(f.server.clone()),
        })
        .collect()
}

/// `user`'s frontend on the server followed, as last seen: the one they're
/// locked to there, or this device was set up to open.
pub(crate) async fn frontend(s: &AppState, user: &User) -> Option<CustomFrontend> {
    let f = of(s, user)?;
    f.screens().seen(f).await?.frontend.clone()
}

/// The frontend `user` is locked to on the server followed: where the app
/// opens here. This device's own server isn't narrowed to it, being theirs;
/// that one is.
pub(crate) async fn locked_frontend(s: &AppState, user: &User) -> Option<String> {
    let f = of(s, user)?;
    let seen = f.screens().seen(f).await?;
    seen.frontend.as_ref().filter(|_| seen.locked).map(|fe| fe.slug.clone())
}

/// What the server followed finds for `q` in the types asked, beside what
/// its listing here does (`listed`): its results of plugins that don't run
/// here, none available from here, and what it couldn't ask. Out of reach,
/// `listed` alone, and a failure saying the server wasn't searched.
pub(crate) async fn search(
    s: &AppState,
    user: &User,
    of_types: &OfTypes,
    q: &str,
    mut listed: Vec<FromPlugin<SearchResult>>,
) -> (Vec<FromPlugin<SearchResult>>, Vec<Failure>) {
    let Some(f) = of(s, user) else { return (listed, vec![]) };
    let types = match &of_types.media_types {
        Types::Any(types) => format!("&media_types={}", enc(&types.join(","))),
        Types::All => String::new(),
    };
    let path = format!("/api/v1/search?q={}{types}", enc(q));
    let asked = f.get_json::<MergedSearch>(&path, crate::body::PLUGIN_ANSWER_MAX);
    let found = match tokio::time::timeout(SEARCH_WAIT, asked).await {
        Ok(Ok(found)) => found,
        Ok(Err(e)) => return (listed, vec![Failure::new(f.host(), e)]),
        Err(_) => {
            let late = crate::body::CallFailed::timed_out("no answer in time");
            return (listed, vec![late.of(f.host())]);
        }
    };
    let new = |r: &FromPlugin<SearchResult>| {
        let same = |l: &&FromPlugin<SearchResult>| {
            (&l.plugin, &l.item.item.media_type, &l.item.item.id)
                == (&r.plugin, &r.item.item.media_type, &r.item.item.id)
        };
        !runs_here(s, &r.plugin) && of_types.has(&r.item.item.media_type) && !listed.iter().any(|l| same(&l))
    };
    let mut theirs: Vec<_> = found.results.into_iter().filter(new).collect();
    for r in &mut theirs {
        r.item.item.available = false;
    }
    listed.append(&mut theirs);
    (listed, found.failures.into_iter().filter(|e| !runs_here(s, &e.plugin)).collect())
}

/// `GET /api/v1/followed`, and the merged views of the server followed as
/// it answers them, for its plugins' screens: they see that server's, not
/// this device's.
pub fn routes() -> Router<AppState> {
    let views = ["calendar", "library/page", "search", "media-types", "tags"];
    let router = Router::new().route("/api/v1/followed", get(followed));
    views.iter().fold(router, |r, view| r.route(&format!("/api/v1/followed/{view}"), get(their_view)))
}

/// Who the user is on the server followed, what they may do there and its
/// media types, as last seen; empty for a server following none.
async fn followed(Can(user, _): Can<ToBrowse>, State(s): State<AppState>) -> Json<FollowedServer> {
    let Some(f) = of(&s, &user) else { return Json(FollowedServer::default()) };
    let server = Some(f.server.clone());
    Json(match f.screens().seen(f).await {
        Some(seen) => FollowedServer {
            server,
            user: seen.user.clone(),
            permissions: seen.permissions.clone(),
            media_types: seen.media_types.clone(),
        },
        None => FollowedServer { server, ..FollowedServer::default() },
    })
}

async fn their_view(Can(user, _): Can<ToBrowse>, State(s): State<AppState>, at: Uri) -> Response {
    let Some(f) = of(&s, &user) else {
        return error(StatusCode::NOT_FOUND, "this server follows none").into_response();
    };
    pass::view(f, &at).await
}
