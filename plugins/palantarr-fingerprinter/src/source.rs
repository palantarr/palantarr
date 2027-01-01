//! A file's bytes, read where they're asked for.

use std::io::{self, Read, Seek, SeekFrom};

/// The most one read takes, whatever a file's own numbers ask for.
const READ_MAX: usize = 1 << 24;

/// `len` bytes to read any part of.
pub struct Source<R> {
    r: R,
    pub len: u64,
}

impl<R: Read + Seek> Source<R> {
    pub fn new(mut r: R) -> io::Result<Self> {
        let len = r.seek(SeekFrom::End(0))?;
        Ok(Source { r, len })
    }

    /// Up to `n` bytes from `at`: fewer where it ends.
    pub fn at(&mut self, at: u64, n: usize) -> io::Result<Vec<u8>> {
        if at >= self.len {
            return Ok(vec![]);
        }
        let mut out = vec![];
        self.r.seek(SeekFrom::Start(at))?;
        (&mut self.r).take(n.min(READ_MAX) as u64).read_to_end(&mut out)?;
        Ok(out)
    }

    /// Whether `magic` is at `at`.
    pub fn is(&mut self, at: u64, magic: &[u8]) -> io::Result<bool> {
        Ok(self.at(at, magic.len())? == magic)
    }

    /// What it reads from.
    pub fn inner(&mut self) -> &mut R {
        &mut self.r
    }
}

/// The big-endian number `N` bytes long at `at` in `b`; none past its end.
pub fn be<const N: usize>(b: &[u8], at: usize) -> Option<u64> {
    b.get(at..at.checked_add(N)?).map(|b| b.iter().fold(0, |n, b| n << 8 | u64::from(*b)))
}

/// The same, little-endian.
pub fn le<const N: usize>(b: &[u8], at: usize) -> Option<u64> {
    b.get(at..at.checked_add(N)?).map(|b| b.iter().rev().fold(0, |n, b| n << 8 | u64::from(*b)))
}
