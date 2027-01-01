//! Locks that are never poisoned.
//!
//! The locks plugins and the server keep guard plain values (caches, maps,
//! a token), and no code holding one panics midway through a change: a
//! poisoned lock is a bug, not a state to recover from. Import the traits
//! and call `locked()`, `reading()` or `writing()` instead of unwrapping.

use std::sync::{Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard};

const POISONED: &str = "a lock holder never panics";

/// Takes a [`Mutex`], treating poisoning as the bug it is.
pub trait Locked<T> {
    fn locked(&self) -> MutexGuard<'_, T>;
}

impl<T> Locked<T> for Mutex<T> {
    fn locked(&self) -> MutexGuard<'_, T> {
        self.lock().expect(POISONED)
    }
}

/// Reads or writes an [`RwLock`], treating poisoning as the bug it is.
pub trait RwLocked<T> {
    fn reading(&self) -> RwLockReadGuard<'_, T>;
    fn writing(&self) -> RwLockWriteGuard<'_, T>;
}

impl<T> RwLocked<T> for RwLock<T> {
    fn reading(&self) -> RwLockReadGuard<'_, T> {
        self.read().expect(POISONED)
    }

    fn writing(&self) -> RwLockWriteGuard<'_, T> {
        self.write().expect(POISONED)
    }
}
