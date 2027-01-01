//! Answers kept for a while: a hit only until its time to live has passed,
//! expired entries dropped as new ones go in, and never more than so many.

use std::{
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

#[cfg(test)]
mod tests {
    use super::*;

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
