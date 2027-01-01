//! Whether a file can be whole, by its own structure alone: the index, map
//! or end its format has is missing, or past the file's own end. Read from
//! its head and its end, never the rest. Only what's certain is said: a
//! format this doesn't know, one that needn't say, or one whose end leaves
//! room for doubt, is let be.

use std::io::{self, Read, Seek};

use serde::{Deserialize, Serialize};

use crate::archive::Format;
use crate::bytes::{be32, be64, le32, le64};
use crate::{SEGMENT, box_at, read_at, vint};

/// Why a file can't be whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Broken {
    /// What's written last of its header isn't there.
    Unfinished,
    /// Something it says it holds is past its end.
    CutShort,
    /// The index it's read by isn't there.
    NoIndex,
}

impl Broken {
    /// In a word or two, to tell files apart by.
    pub fn label(self) -> &'static str {
        match self {
            Broken::Unfinished => "Not finished",
            Broken::CutShort => "Cut short",
            Broken::NoIndex => "No index",
        }
    }

    /// Why, said of the file.
    pub fn why(self) -> &'static str {
        match self {
            Broken::Unfinished => "it isn't finished: what made it stopped before its end, or is still at it",
            Broken::CutShort => "it's cut short: some of what it says it holds is past its end",
            Broken::NoIndex => "it has no index, which is written last: it isn't finished, or is cut short",
        }
    }
}

/// How much of a file's start [`broken_head`] reads.
pub const BROKEN_HEAD: usize = 64;
/// How many of an MP4's boxes are followed: a whole one has a few.
const BOXES_MAX: usize = 64;
/// The most of a 7z's index read.
const INDEX_MAX: u64 = 1024 * 1024;

/// Why the file at `path` can't be whole, if it says so. A volume of an
/// archive kept in several (`.001`) says nothing by itself.
pub fn broken(path: &std::path::Path) -> io::Result<Option<Broken>> {
    let volume = |e: &std::ffi::OsStr| e.to_string_lossy().bytes().all(|b| b.is_ascii_digit());
    if path.extension().is_some_and(volume) {
        return Ok(None);
    }
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    broken_reader(&mut f, len)
}

/// [`broken`], of `r` (`len` bytes long).
pub fn broken_reader<R: Read + Seek>(r: &mut R, len: u64) -> io::Result<Option<Broken>> {
    let head = read_at(r, 0, BROKEN_HEAD as u64, len)?;
    if head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return matroska(r, len);
    }
    if head.len() >= 8 && (crate::MP4_TOP.contains(&&head[4..8]) || &head[4..8] == b"styp") {
        return mp4(r, len);
    }
    match crate::archive::format(&head) {
        Some(Format::Zip) => crate::archive::zip_broken(r, len),
        Some(Format::SevenZ) => sevenz(r, &head, len),
        _ => Ok(broken_head(&head, Some(len))),
    }
}

/// Why a file starting `head` (its first [`BROKEN_HEAD`] bytes), `len` long
/// where that's known, can't be whole, for a format whose head is enough to
/// say: a CHD (version 5), by where its map is, which is written last.
pub fn broken_head(head: &[u8], len: Option<u64>) -> Option<Broken> {
    if !head.starts_with(b"MComprHD") || be32(head, 12) != Some(5) {
        return None;
    }
    match be64(head, 40)? {
        0 => Some(Broken::Unfinished),
        map => len.is_some_and(|len| map >= len).then_some(Broken::CutShort),
    }
}

/// By its segment, which says how long it is (or needn't).
fn matroska<R: Read + Seek>(r: &mut R, len: u64) -> io::Result<Option<Broken>> {
    let head = read_at(r, 0, 4096, len)?;
    let mut at = 0;
    while let Some(first) = head.get(at) {
        let id_len = first.leading_zeros() as usize + 1;
        let Some(id) = head.get(at..at + id_len).filter(|_| id_len <= 4) else { break };
        let id = id.iter().fold(0u32, |a, b| (a << 8) | u32::from(*b));
        let Some((Some(size), size_len)) = vint(&head, at + id_len) else { break };
        let end = ((at + id_len + size_len) as u64).saturating_add(size);
        if id == SEGMENT {
            return Ok((end > len).then_some(Broken::CutShort));
        }
        let Ok(next) = usize::try_from(end) else { break };
        at = next;
    }
    Ok(None)
}

/// By its boxes: its index (`moov`) not among them, or it or the media past
/// the file's end. A fragment's index, and a picture's, is another.
fn mp4<R: Read + Seek>(r: &mut R, len: u64) -> io::Result<Option<Broken>> {
    let (mut at, mut media, mut index) = (0u64, false, false);
    let without = |media: bool, index: bool| (media && !index).then_some(Broken::NoIndex);
    for _ in 0..BOXES_MAX {
        if at == len {
            return Ok(without(media, index));
        }
        let Some((kind, size, _)) = box_at(r, at, len)? else { return Ok(None) };
        match &kind {
            b"moof" | b"meta" => return Ok(None),
            // Room made for it, and nothing written there.
            [0, 0, 0, 0] => return Ok(without(media, index)),
            b"moov" => index = true,
            b"mdat" => media = true,
            _ => {}
        }
        let end = at.saturating_add(size);
        if end > len {
            return Ok(matches!(&kind, b"moov" | b"mdat").then_some(Broken::CutShort));
        }
        at = end;
    }
    Ok(None)
}

/// By its head, which says where its index is, and that index's CRC.
fn sevenz<R: Read + Seek>(r: &mut R, head: &[u8], len: u64) -> io::Result<Option<Broken>> {
    let Some(start) = head.get(8..32) else { return Ok(None) };
    if start.iter().all(|b| *b == 0) {
        return Ok(Some(Broken::Unfinished));
    }
    let (Some(at), Some(size), Some(crc)) = (le64(start, 4), le64(start, 12), le32(start, 20)) else {
        return Ok(None);
    };
    if le32(start, 0) != Some(crc32fast::hash(&start[4..])) {
        return Ok(None);
    }
    let at = at.saturating_add(32);
    if at.saturating_add(size) > len {
        return Ok(Some(Broken::CutShort));
    }
    if size == 0 || size > INDEX_MAX {
        return Ok(None);
    }
    Ok((crc32fast::hash(&read_at(r, at, size, len)?) != crc).then_some(Broken::NoIndex))
}
