//! An entry of a zip read a part at a time is the entry, and no part unpacks
//! what the ones before it did.
#![allow(clippy::unwrap_used)]

use std::{
    cell::Cell,
    io::{self, Cursor, Read, Seek, SeekFrom},
};

use palantarr_probe::{
    Inside, Mark,
    testing::{In, noise, zip},
};

/// `len` bytes, each run of them there twice.
fn made(len: usize) -> Vec<u8> {
    noise(len / 2).chunks(9_000).flat_map(|run| [run, run].concat()).collect()
}

/// A zip, and how much of it was read.
struct Counted<'a>(Cursor<&'a [u8]>, &'a Cell<u64>);

impl Read for Counted<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.0.read(buf)?;
        self.1.set(self.1.get() + n as u64);
        Ok(n)
    }
}

impl Seek for Counted<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.0.seek(to)
    }
}

/// `count` bytes of the zip's one entry from `at`, reached by `mark`; and
/// the last mark passed.
fn part(zip: &[u8], read: &Cell<u64>, (at, count): (u64, usize), mark: Option<Mark>) -> (Vec<u8>, Option<Mark>) {
    let mut entry = Inside::open(Counted(Cursor::new(zip), read), zip.len() as u64, "a.bin").unwrap().unwrap();
    entry.go_to(at, mark).unwrap();
    let mut bytes = Vec::new();
    entry.by_ref().take(count as u64).read_to_end(&mut bytes).unwrap();
    (bytes, entry.mark())
}

#[test]
fn parts_read_one_after_another_are_the_entry_each_unpacked_once() {
    let whole = made(20 << 20);
    for deflated in [true, false] {
        let packed = zip(&[In("before", b"it", true), In("a.bin", &whole, deflated), In("after", b"it", false)]);
        for size in [700_001, 4 << 20] {
            let (read, mut mark) = (Cell::new(0), None);
            for (n, expected) in whole.chunks(size).enumerate() {
                let kept = mark.as_ref().map(|m: &Mark| Mark::from_bytes(&m.to_bytes()).unwrap());
                let (bytes, next) = part(&packed, &read, ((n * size) as u64, size), kept);
                assert!(bytes == expected, "part {n} of {size}, deflated: {deflated}");
                mark = next;
            }
            assert_eq!(mark.is_some(), deflated, "what's stored needs none");
            let most = packed.len() as u64 * 3;
            assert!(read.get() < most, "{} read of {} for parts of {size}", read.get(), packed.len());
        }
    }
}

#[test]
fn a_part_is_the_same_from_anywhere_with_a_mark_or_without() {
    let whole = made(3 << 20);
    let packed = zip(&[In("a.bin", &whole, true)]);
    let read = Cell::new(0);
    let (_, mark) = part(&packed, &read, (0, 2 << 20), None);
    // One of a place past what's asked for is no help, and no harm.
    for at in [0, 1, 32_768, 999_999, 2 << 20, (3 << 20) - 5] {
        for mark in [None, mark.clone()] {
            let (bytes, _) = part(&packed, &read, (at, 70_000), mark);
            let expected = &whole[at as usize..whole.len().min(at as usize + 70_000)];
            assert!(bytes == expected, "from {at}");
        }
    }
}

#[test]
fn what_cant_be_read_is_an_error_and_what_isnt_packed_so_is_none() {
    let whole = made(1 << 20);
    let mut packed = zip(&[In("a.bin", &whole, true)]);
    let open = |zip: &[u8], name: &str| Inside::open(Cursor::new(zip.to_vec()), zip.len() as u64, name).unwrap();
    assert!(open(&packed, "b.bin").is_none());
    assert!(open(b"not a zip", "a.bin").is_none());
    packed[36..400].fill(0xFF);
    let mut to = Vec::new();
    assert!(open(&packed, "a.bin").unwrap().read_to_end(&mut to).is_err(), "damaged");
    assert!(open(&packed, "a.bin").unwrap().go_to(2 << 20, None).is_err(), "past its end");
    for not in [&b""[..], &[0; 18], &[9; 18 + (32 << 10)]] {
        assert_eq!(Mark::from_bytes(not), None);
    }
}
