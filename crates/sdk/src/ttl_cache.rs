//! Answers kept for a while: a hit only until its time to live has passed,
//! expired entries dropped as new ones go in, and never more than so many.
//! [`LastGood`] asks again past it, and has the last answer stand if that
//! fails.

use std::{
    fmt::Display,
    future::Future,
    hash::Hash,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use crate::{least_used::LeastUsed, sync::Locked};

/// A map whose entries last `ttl`, up to so many: past it, the one asked for
/// longest ago goes. Clones share their entries.
#[derive(Debug)]
pub struct TtlCache<K, V> {
    ttl: Duration,
    entries: Arc<Mutex<LeastUsed<K, (Instant, V)>>>,
}

impl<K, V> Clone for TtlCache<K, V> {
    fn clone(&self) -> Self {
        Self { ttl: self.ttl, entries: self.entries.clone() }
    }
}

impl<K: Eq + Hash + Clone, V: Clone> TtlCache<K, V> {
    /// Of up to `most` entries: as many of its values as fit in a small part
    /// of what a plugin's container has (64 MiB, unless its admin gives it
    /// more).
    pub fn new(ttl: Duration, most: usize) -> Self {
        Self { ttl, entries: Arc::new(Mutex::new(LeastUsed::new(most))) }
    }

    /// `key`'s value, while it's younger than the TTL.
    pub fn get(&self, key: &K) -> Option<V> {
        self.get_at(key, Instant::now())
    }

    /// Keeps `value` for `key`, dropping whatever has expired.
    pub fn insert(&self, key: K, value: V) {
        self.insert_at(key, value, Instant::now());
    }

    fn get_at(&self, key: &K, now: Instant) -> Option<V> {
        let mut entries = self.entries.locked();
        let (at, value) = entries.get(key)?;
        self.fresh(*at, now).then(|| value.clone())
    }

    fn insert_at(&self, key: K, value: V, now: Instant) {
        let mut entries = self.entries.locked();
        entries.retain(|(at, _)| self.fresh(*at, now));
        entries.insert(key, (now, value), 1);
    }

    fn fresh(&self, at: Instant, now: Instant) -> bool {
        now.saturating_duration_since(at) < self.ttl
    }
}

/// An upstream's answers, each used for a while before it's asked again,
/// and for longer while it fails: an outage there doesn't empty what was
/// already read. Clones share their entries.
#[derive(Debug)]
pub struct LastGood<K, V> {
    fresh_for: Duration,
    kept: TtlCache<K, (Instant, V)>,
}

impl<K, V> Clone for LastGood<K, V> {
    fn clone(&self) -> Self {
        Self { fresh_for: self.fresh_for, kept: self.kept.clone() }
    }
}

impl<K: Eq + Hash + Clone + Send, V: Clone + Send> LastGood<K, V> {
    /// Answers asked for again after `fresh_for`, standing up to `kept_for`
    /// while that fails; up to `most` of them, as [`TtlCache::new`] has it.
    pub fn new(fresh_for: Duration, kept_for: Duration, most: usize) -> Self {
        Self { fresh_for, kept: TtlCache::new(kept_for, most) }
    }

    /// `key`'s answer: the one kept, while it's fresh; else what `ask` gives;
    /// if that fails, the one kept, `what` said in the log to have failed.
    pub async fn get_or<E: Display>(
        &self,
        key: K,
        what: &str,
        ask: impl Future<Output = Result<V, E>> + Send,
    ) -> Result<V, E> {
        let kept = self.kept.get(&key);
        if let Some((at, value)) = &kept
            && at.elapsed() < self.fresh_for
        {
            return Ok(value.clone());
        }
        match (ask.await, kept) {
            (Ok(value), _) => {
                self.kept.insert(key, (Instant::now(), value.clone()));
                Ok(value)
            }
            (Err(e), Some((_, value))) => {
                crate::log::warn!(error = e; "{what} failed: its last answer stands");
                Ok(value)
            }
            (Err(e), None) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_last_answer_stands_while_asking_again_fails() {
        let ok = async |cache: &LastGood<_, _>, n| cache.get_or("a", "it", async { Ok::<i32, String>(n) }).await;
        let down =
            async |cache: &LastGood<_, _>| cache.get_or("a", "it", async { Err::<i32, _>("down".to_owned()) }).await;

        let long = LastGood::new(TTL, TTL, 10);
        assert_eq!(down(&long).await, Err("down".to_owned()), "nothing read yet");
        assert_eq!(ok(&long, 1).await, Ok(1));
        assert_eq!(ok(&long, 2).await, Ok(1), "fresh: not asked again");

        let lapsing = LastGood::new(Duration::ZERO, TTL, 10);
        assert_eq!(ok(&lapsing, 1).await, Ok(1));
        assert_eq!(down(&lapsing).await, Ok(1), "the last one");
        assert_eq!(ok(&lapsing, 2).await, Ok(2), "answering again");

        let forgotten = LastGood::new(Duration::ZERO, Duration::ZERO, 10);
        assert_eq!(ok(&forgotten, 1).await, Ok(1));
        assert_eq!(down(&forgotten).await, Err("down".to_owned()), "not for ever");
    }

    const TTL: Duration = Duration::from_secs(60);

    #[test]
    fn a_value_is_a_hit_until_its_ttl_has_passed() {
        let cache = TtlCache::new(TTL, 10);
        let t0 = Instant::now();
        cache.insert_at("a", 1, t0);
        assert_eq!(cache.get_at(&"a", t0 + TTL - Duration::from_millis(1)), Some(1));
        assert_eq!(cache.get_at(&"a", t0 + TTL), None);
        assert_eq!(cache.get_at(&"b", t0), None);
    }

    #[test]
    fn inserting_drops_expired_entries_and_keeps_fresh_ones() {
        let cache = TtlCache::new(TTL, 10);
        let t0 = Instant::now();
        cache.insert_at("old", 1, t0);
        cache.insert_at("young", 2, t0 + TTL / 2);
        cache.insert_at("new", 3, t0 + TTL);
        let held = ["old", "young", "new"].map(|k| cache.entries.locked().get(k).is_some());
        assert_eq!(held, [false, true, true]);
    }

    #[test]
    fn however_many_go_in_no_more_are_kept_than_it_holds() {
        let cache = TtlCache::new(TTL, 100);
        for n in 0..10_000 {
            cache.insert(n, n);
        }
        assert_eq!((0..10_000).filter(|n| cache.get(n).is_some()).count(), 100);
        assert_eq!(cache.get(&9_999), Some(9_999));
    }

    #[test]
    fn clones_share_their_entries() {
        let cache = TtlCache::new(TTL, 10);
        cache.clone().insert("a", 1);
        assert_eq!(cache.get(&"a"), Some(1));
    }
}
