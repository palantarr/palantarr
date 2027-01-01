//! Integers read out of a header's bytes, at an offset: none when the
//! bytes run out.

/// The `N` bytes at `at`, as `from` reads them.
fn read<const N: usize, T>(b: &[u8], at: usize, from: fn([u8; N]) -> T) -> Option<T> {
    Some(from(b.get(at..at.checked_add(N)?)?.try_into().ok()?))
}

pub(crate) fn be16(b: &[u8], at: usize) -> Option<u16> {
    read(b, at, u16::from_be_bytes)
}

pub(crate) fn be32(b: &[u8], at: usize) -> Option<u32> {
    read(b, at, u32::from_be_bytes)
}

pub(crate) fn be64(b: &[u8], at: usize) -> Option<u64> {
    read(b, at, u64::from_be_bytes)
}

pub(crate) fn le16(b: &[u8], at: usize) -> Option<u16> {
    read(b, at, u16::from_le_bytes)
}

pub(crate) fn le32(b: &[u8], at: usize) -> Option<u32> {
    read(b, at, u32::from_le_bytes)
}

pub(crate) fn le64(b: &[u8], at: usize) -> Option<u64> {
    read(b, at, u64::from_le_bytes)
}
