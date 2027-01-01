//! The server's time, which a test moves on rather than waits for.

use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

/// Now, plus however far a test moved it on. Shared by its clones.
#[derive(Clone, Default, Debug)]
pub struct Clock(Arc<AtomicU64>);

impl Clock {
    pub fn now(&self) -> Instant {
        Instant::now() + Duration::from_millis(self.0.load(Ordering::Relaxed))
    }

    /// How long ago `then` was.
    pub fn since(&self, then: Instant) -> Duration {
        self.now().saturating_duration_since(then)
    }

    pub fn advance(&self, by: Duration) {
        self.0.fetch_add(by.as_millis() as u64, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advancing_moves_every_clone_on() {
        let clock = Clock::default();
        let other = clock.clone();
        let then = clock.now();
        other.advance(Duration::from_secs(60));
        assert!(clock.since(then) >= Duration::from_secs(60));
        assert!(other.since(then) >= Duration::from_secs(60));
    }
}
