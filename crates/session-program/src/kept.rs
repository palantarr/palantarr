//! Sessions a plugin keeps, each a program's: shown on a stream, and asked
//! after by the server.

use palantarr_sdk::{
    SessionState,
    runtime::{Acting, KeptSessions, PluginError, SessionPlayer, SessionStream},
};

use crate::wire::End;

/// One of them.
pub trait Session: Send + Sync + 'static {
    /// Shows it on `player`'s stream, in place of the one before.
    fn show(&self, player: SessionPlayer);

    /// Whom it's for.
    fn acting(&self) -> &Acting;

    /// How it ended, once it has.
    fn ended(&self) -> Option<End>;
}

/// A stream of session `id`, shown on it.
pub fn stream<S: Session>(sessions: &KeptSessions<S>, id: &str) -> Result<SessionStream, PluginError> {
    let (session, stream, player) = sessions.stream(id)?;
    session.show(player);
    Ok(stream)
}

/// Where session `id` stands, kept alive while it runs: the call that asks
/// brings a newer grant for whom it's for. One that has ended is let go.
pub fn alive<S: Session>(sessions: &KeptSessions<S>, id: &str) -> SessionState {
    let gone = SessionState::Ended { message: None };
    if !sessions.alive(id) {
        return gone;
    }
    let Some(session) = sessions.get(id) else { return gone };
    session.acting().renew();
    let Some(end) = session.ended() else { return SessionState::Running };
    sessions.end(id);
    SessionState::Ended { message: Some(end.message) }
}

#[cfg(test)]
mod tests {
    use std::{sync::Mutex, time::Duration};

    use palantarr_sdk::{ToPlayer, runtime::SessionOut, sync::Locked as _};

    use super::*;

    struct One(Acting, Mutex<Option<End>>);

    impl Session for One {
        fn show(&self, player: SessionPlayer) {
            tokio::spawn(
                async move { player.say(ToPlayer::Ended { message: None, failed: false, retry: true }).await },
            );
        }
        fn acting(&self) -> &Acting {
            &self.0
        }
        fn ended(&self) -> Option<End> {
            self.1.locked().clone()
        }
    }

    #[tokio::test]
    async fn a_session_is_shown_and_runs_until_it_ends_or_is_let_go() {
        let sessions = KeptSessions::new(2);
        let one = || One(Acting::now(), Mutex::default());
        let start = || sessions.start(Duration::from_secs(60), one()).unwrap().unwrap();
        let (id, other) = (start(), start());
        let mut shown = stream(&sessions, &id).unwrap();
        assert!(matches!(shown.to_player.recv().await, Some(SessionOut::Say(ToPlayer::Ended { .. }))));
        assert!(stream(&sessions, "none").is_err());

        assert_eq!(alive(&sessions, &id), SessionState::Running);
        *sessions.get(&id).unwrap().1.locked() = Some(End::failed("No disc"));
        assert_eq!(alive(&sessions, &id), SessionState::Ended { message: Some("No disc".into()) });
        assert_eq!(alive(&sessions, &id), SessionState::Ended { message: None }, "said once, then gone");
        sessions.end(&other);
        assert_eq!(alive(&sessions, &other), SessionState::Ended { message: None });
    }
}
