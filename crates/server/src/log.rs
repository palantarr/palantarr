//! What the server did of late, for the app's Log page: the last of its own
//! log, in memory, and what plugins elsewhere say they logged as they
//! register. Nothing is written down: a restart begins it again. The whole
//! log is the deployment's (stdout, OTLP: see [`palantarr_sdk::telemetry`]).

use std::{
    convert::Infallible,
    sync::{Arc, LazyLock},
    time::Duration,
};

use axum::{extract::State, http::HeaderMap, response::Response};
use futures::stream;
use palantarr_sdk::log::recent::{Bounds, Recent};
use serde_json::json;
use tokio::sync::watch;
use tracing::Level;

use crate::{
    api::AppState,
    auth::User,
    events::{last_event_id, sse},
    users::{Can, Permission, ToRunFixes},
};

const BOUNDS: Bounds = Bounds { entries: 2000, bytes: 2 << 20 };

/// How long what's logged at once is gathered, to go together.
const GATHERED: Duration = Duration::from_millis(200);

/// Whose information is news: the server starting and stopping, plugins
/// coming and going, jobs, installs.
const NEWS: [&str; 6] = [
    "palantarr_server",
    "palantarr_server::registry",
    "palantarr_server::jobs",
    "palantarr_server::defaults",
    "palantarr_server::k8s_installer",
    "palantarr_server::plugin_host::wasm",
];

/// This process's: one, as its log is.
pub fn recent() -> Arc<Recent> {
    static RECENT: LazyLock<Arc<Recent>> = LazyLock::new(|| Arc::new(Recent::new(BOUNDS, keeps)));
    RECENT.clone()
}

/// What of the log is kept, and whether it's news.
pub fn keeps(level: &Level, target: &str) -> Option<bool> {
    (*level <= Level::INFO).then(|| *level <= Level::WARN || target == "audit" || NEWS.contains(&target))
}

/// `GET /api/v1/log`: Server-Sent Events, each `{ began, whole, entries }`:
/// first all that's kept (`whole`), then what's logged, as it is. Opened
/// again after a break, it goes on from where it was; after a restart,
/// whole. For who may run the Doctor's fixes, for as long as they may.
pub async fn stream(Can(user, _): Can<ToRunFixes>, State(s): State<AppState>, headers: HeaderMap) -> Response {
    let run = s.log.began().timestamp_millis();
    let sent = last_event_id(&headers)
        .and_then(|id| id.split_once('-').map(|(run, id)| (run.to_owned(), id.to_owned())))
        .filter(|(of, _)| *of == run.to_string())
        .and_then(|(_, id)| id.parse().ok());
    let following = Following { logged: s.log.last(), closing: s.events.closing(), s, user, sent };
    sse(stream::unfold(following, async |mut f| f.next().await.map(|event| (Ok::<_, Infallible>(event), f))))
}

/// A browser following the log.
struct Following {
    s: AppState,
    user: User,
    /// The last entry it has; none, it has yet to be sent any.
    sent: Option<u64>,
    logged: watch::Receiver<u64>,
    closing: watch::Receiver<bool>,
}

impl Following {
    /// What to send next, once there is anything; none, the stream ends:
    /// the server is stopping, or they may no longer read it.
    async fn next(&mut self) -> Option<axum::response::sse::Event> {
        if self.sent.is_some_and(|sent| *self.logged.borrow_and_update() <= sent) {
            tokio::select! {
                more = self.logged.changed() => more.ok()?,
                _ = self.closing.wait_for(|c| *c) => return None,
            }
            tokio::time::sleep(GATHERED).await;
        }
        if *self.closing.borrow() || !self.may().await {
            return None;
        }
        let whole = self.sent.is_none();
        let entries = self.s.log.after(self.sent.unwrap_or(0));
        let sent = entries.last().map(|e| e.id).or(self.sent).unwrap_or(0);
        self.sent = Some(sent);
        let began = self.s.log.began();
        let id = format!("{}-{sent}", began.timestamp_millis());
        let data = json!({ "began": began, "whole": whole, "entries": entries });
        Some(axum::response::sse::Event::default().id(id).data(data.to_string()))
    }

    /// Whether its user may still read it; unsure is no.
    async fn may(&self) -> bool {
        let standing = self.s.users.standing_of(&self.s.store, &self.user).await;
        standing.is_ok_and(|now| now.permissions.contains(&Permission::RunFixes))
    }
}
