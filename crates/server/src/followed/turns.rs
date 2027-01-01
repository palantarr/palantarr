//! When a pass runs by itself: every [`FOLLOW_EVERY`], and as soon as a
//! plugin here keeps a file for the user ([`Soon`]), so one saved just
//! before the device sleeps is on its server. Only a file: where the user
//! got to in a book changes with every page, and waits its turn.

use std::time::Duration;

use tokio::sync::Notify;

use crate::{
    api::AppState,
    follow::{PassReport, pass},
};

/// How often a pass runs.
pub const FOLLOW_EVERY: Duration = Duration::from_secs(30);
/// How long after the first of a few files a pass begins: they go in one.
const GATHERED: Duration = Duration::from_secs(1);

/// That something here goes now, not when its turn comes.
#[derive(Default)]
pub(crate) struct Soon(Notify);

/// Has a pass run soon if a write or removal in `plugin`'s `collection` for
/// `owner` is one that does: its documents name files, and go to the server
/// followed for that user.
pub(crate) fn kept(s: &AppState, plugin: &str, owner: &str, collection: &str) {
    let Some(f) = s.follows.as_ref().filter(|f| f.owner == owner) else { return };
    if s.registry.user_collection(plugin, collection).is_some_and(|c| c.files && c.follows_user()) {
        f.soon.0.notify_one();
    }
}

/// Passes while the server runs, each failure logged. One that stopped
/// short waits its turn: the server isn't asked over and over.
pub async fn run(state: AppState) {
    let Some(soon) = state.follows.as_ref().map(|f| f.soon.clone()) else { return };
    let mut tick = tokio::time::interval(FOLLOW_EVERY);
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            () = soon.0.notified() => tokio::time::sleep(GATHERED).await,
        }
        crate::start::turn("following", async { said(&pass(&state).await) }).await;
    }
}

/// What a pass is logged as: a warning when it stopped short, a line when
/// it moved anything, nothing when there was nothing to do.
pub(crate) fn said(report: &PassReport) -> Option<&'static str> {
    match &report.error {
        Some(error) => {
            tracing::warn!(%error, ?report, "following: a pass stopped short, to go on next time");
            Some("stopped short")
        }
        None if *report != PassReport::default() => {
            tracing::info!(?report, "following: in step");
            Some("in step")
        }
        None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pass_is_logged_when_it_stopped_short_or_moved_something() {
        assert_eq!(said(&PassReport::default()), None);
        assert_eq!(said(&PassReport { pulled: 1, ..Default::default() }), Some("in step"));
        let short = PassReport { error: Some("unreachable".into()), ..Default::default() };
        assert_eq!(said(&short), Some("stopped short"));
    }
}
