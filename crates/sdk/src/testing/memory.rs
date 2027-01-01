//! What a test's process holds, counted: a binary that takes [`Counting`] as
//! its global allocator can say what a thing it runs keeps.

use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicUsize, Ordering},
};

static HELD: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);

/// The system's allocator, counting the bytes held now and the most held
/// since [`Counting::from_here`].
///
/// ```ignore
/// #[global_allocator]
/// static COUNTING: Counting = Counting;
/// ```
pub struct Counting;

impl Counting {
    fn took(n: usize) {
        MOST.fetch_max(HELD.fetch_add(n, Ordering::Relaxed) + n, Ordering::Relaxed);
    }

    pub fn held() -> usize {
        HELD.load(Ordering::Relaxed)
    }

    /// Counts the most held from now on; what's held now.
    pub fn from_here() -> usize {
        MOST.store(Self::held(), Ordering::Relaxed);
        Self::held()
    }

    pub fn most() -> usize {
        MOST.load(Ordering::Relaxed)
    }
}

// SAFETY: every call is the system allocator's own, only counted.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        Self::took(l.size());
        // SAFETY: as the caller promised.
        unsafe { System.alloc(l) }
    }

    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        HELD.fetch_sub(l.size(), Ordering::Relaxed);
        // SAFETY: as the caller promised.
        unsafe { System.dealloc(p, l) }
    }
}
