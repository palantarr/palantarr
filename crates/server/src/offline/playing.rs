//! What's being played of what's kept, and when each was last opened: a
//! copy in use is neither replaced nor let go, and the one opened least
//! lately goes first.

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use chrono::{TimeDelta, Utc};
use palantarr_sdk::sync::{Locked as _, RwLocked as _};

use super::{ItemKey, Offline};

/// How long after a viewer last read a kept item it's still taken for open:
/// one that's read ahead, or paused, reads nothing for a while.
const OPEN_FOR: Duration = crate::grants::ASSET_GRANT_TTL;
/// How often at most an item's last opening is written down.
const OPENED_EVERY: TimeDelta = TimeDelta::minutes(1);

/// The reads of an item under way, and when it was last read.
struct Reads {
    under_way: usize,
    last: Instant,
}

#[derive(Default)]
pub(super) struct Plays(HashMap<ItemKey, Reads>);

/// A read of a kept item by a viewer, for as long as it's held.
pub(super) struct Playing {
    copy: Arc<Offline>,
    key: ItemKey,
}

impl Drop for Playing {
    fn drop(&mut self) {
        if let Some(r) = self.copy.plays.locked().0.get_mut(&self.key) {
            r.under_way = r.under_way.saturating_sub(1);
            r.last = Instant::now();
        }
    }
}

impl Offline {
    /// Notes that a viewer reads `key`, until what's returned is dropped.
    pub(super) async fn playing(self: &Arc<Self>, key: &ItemKey) -> Playing {
        {
            let mut plays = self.plays.locked();
            plays.0.retain(|_, r| r.under_way > 0 || r.last.elapsed() < OPEN_FOR);
            let r = plays.0.entry(key.clone()).or_insert(Reads { under_way: 0, last: Instant::now() });
            r.under_way += 1;
            r.last = Instant::now();
        }
        let now = Utc::now();
        let written = self.kept.reading().get(key).and_then(|r| r.opened_at);
        if written.is_none_or(|at| now - at >= OPENED_EVERY)
            && let Err(error) = self.amend(key, |r| r.opened_at = Some(now)).await
        {
            tracing::warn!(?key, %error, "when a kept item was opened couldn't be noted");
        }
        Playing { copy: self.clone(), key: key.clone() }
    }

    /// Every kept item is taken for closed, whatever was read lately.
    pub fn all_closed(&self) {
        self.plays.locked().0.clear();
    }

    /// Whether a viewer has `key` open, as far as its reads say.
    pub(super) fn in_play(&self, key: &ItemKey) -> bool {
        self.plays.locked().0.get(key).is_some_and(|r| r.under_way > 0 || r.last.elapsed() < OPEN_FOR)
    }
}
