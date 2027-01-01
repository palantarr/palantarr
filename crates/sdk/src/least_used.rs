//! A map kept within a size: past it, what was asked for longest ago goes.
//! What a plugin keeps of titles, pages or answers belongs in one
//! ([`TtlCache`](crate::TtlCache),
//! [`CatalogueCache`](crate::catalogue_cache::CatalogueCache)), or it grows
//! with the library until the plugin is ended for its memory.

use std::{borrow::Borrow, collections::HashMap, hash::Hash};

#[derive(Debug)]
struct Entry<V> {
    value: V,
    size: usize,
    /// The turn it was last put or asked for.
    used: u64,
}

/// See the module. A size is whatever its user counts in: entries, bytes.
#[derive(Debug)]
pub(crate) struct LeastUsed<K, V> {
    most: usize,
    size: usize,
    turn: u64,
    entries: HashMap<K, Entry<V>>,
}

impl<K: Eq + Hash + Clone, V> LeastUsed<K, V> {
    /// Holding up to `most`.
    pub fn new(most: usize) -> Self {
        LeastUsed { most, size: 0, turn: 0, entries: HashMap::new() }
    }

    pub fn get<Q: Eq + Hash + ?Sized>(&mut self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
    {
        self.turn += 1;
        let entry = self.entries.get_mut(key)?;
        entry.used = self.turn;
        Some(&entry.value)
    }

    /// Keeps `value`, which takes `size`, letting go what makes room for it:
    /// one that takes more than there is isn't kept.
    pub fn insert(&mut self, key: K, value: V, size: usize) {
        self.remove(&key);
        if size > self.most {
            return;
        }
        while self.size + size > self.most {
            let Some(oldest) = self.entries.iter().min_by_key(|(_, e)| e.used).map(|(k, _)| k.clone()) else { break };
            self.remove(&oldest);
        }
        self.turn += 1;
        self.size += size;
        self.entries.insert(key, Entry { value, size, used: self.turn });
    }

    /// Lets go what `keep` doesn't say.
    pub fn retain(&mut self, keep: impl Fn(&V) -> bool) {
        self.entries.retain(|_, e| keep(&e.value));
        self.size = self.entries.values().map(|e| e.size).sum();
    }

    fn remove(&mut self, key: &K) {
        if let Some(gone) = self.entries.remove(key) {
            self.size -= gone.size;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn past_its_size_what_was_asked_for_longest_ago_goes() {
        let mut held = LeastUsed::new(3);
        for key in ["a", "b", "c"] {
            held.insert(key, key, 1);
        }
        assert_eq!(held.get("a").copied(), Some("a"));
        held.insert("d", "d", 1);
        assert_eq!(held.get("b").copied(), None, "asked for longest ago");
        assert_eq!(
            [held.get("a").copied(), held.get("c").copied(), held.get("d").copied()].map(|v| v.is_some()),
            [true; 3]
        );
    }

    #[test]
    fn it_never_holds_more_than_its_size_whatever_goes_in() {
        let mut held = LeastUsed::new(10);
        for n in 0..1_000usize {
            held.insert(n % 37, n, n % 13);
            let sum: usize = held.entries.values().map(|e| e.size).sum();
            assert_eq!(held.size, sum);
            assert!(sum <= 10, "{sum}");
        }
    }

    #[test]
    fn one_put_again_takes_its_new_size_and_one_too_big_isnt_kept() {
        let mut held = LeastUsed::new(10);
        held.insert("a", 1, 8);
        held.insert("a", 2, 4);
        held.insert("b", 3, 6);
        assert_eq!((held.get("a").copied(), held.size), (Some(2), 10));
        held.insert("a", 4, 11);
        assert_eq!(
            (held.get("a").copied(), held.get("b").copied(), held.size),
            (None, Some(3), 6),
            "nor what it was before"
        );
    }
}
