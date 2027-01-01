//! The files in a disc's image (UDF, ECMA-167): a DVD's, and a Blu-ray's,
//! whose directory is in a partition of its own. Only what finds a folder's
//! files is read, and nothing it says is trusted: a part that isn't there
//! ends the search.

use std::io::{self, Read, Seek};

use crate::bytes::{le16, le32, le64};
use crate::read_at;

pub(crate) const BLOCK: u64 = 2048;
/// Where the first block to read is.
const ANCHOR: u64 = 256;
/// What each block says it is, in its first two bytes.
const ANCHOR_TAG: u16 = 2;
const PARTITION: u16 = 5;
const VOLUME: u16 = 6;
const VOLUME_END: u16 = 8;
const FILE_SET: u16 = 256;
const NAMED: u16 = 257;
const MORE_EXTENTS: u16 = 258;
const FILE: u16 = 261;
const FILE_EXTENDED: u16 = 266;

/// The most read of what an image says of itself, whatever sizes it gives.
const VOLUME_BLOCKS: u64 = 64;
const FOLDER_MAX: u64 = 4 << 20;
const EXTENTS_MAX: usize = 1 << 16;
const CHAIN_MAX: usize = 256;
/// How much is read at once: a folder's entries lie together.
const WINDOW: u64 = 128 << 10;

/// `len` bytes at a block of a partition; not `there`, they're holes.
#[derive(Clone, Copy, Debug)]
struct Extent {
    part: usize,
    block: u32,
    len: u64,
    there: bool,
}

/// A file or folder: how long it is, and where.
#[derive(Clone, Debug)]
pub(crate) struct Entry {
    pub(crate) name: String,
    pub(crate) len: u64,
    extents: Vec<Extent>,
    /// The bytes themselves, of a small one kept in its own entry.
    held: Option<Vec<u8>>,
}

enum Part {
    /// By the block it starts at.
    Plain(u64),
    /// In a file of another's.
    Within(Vec<Extent>),
}

/// An image, read.
pub(crate) struct Image<'a, R> {
    r: &'a mut R,
    len: u64,
    window: (u64, Vec<u8>),
    parts: Vec<Part>,
}

/// Where an entry is.
type At = (usize, u32);

fn tag(b: &[u8]) -> Option<u16> {
    le16(b, 0)
}

/// A long address: its length, and where.
fn long(b: &[u8], at: usize) -> Option<(u32, At)> {
    Some((le32(b, at)?, (le16(b, at + 8)?.into(), le32(b, at + 4)?)))
}

/// A name as UDF writes it: a byte or two a character.
fn text(b: &[u8]) -> String {
    match b.split_first() {
        Some((8, name)) => name.iter().map(|c| char::from(*c)).collect(),
        Some((16, name)) => {
            let units: Vec<u16> = name.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
            String::from_utf16_lossy(&units)
        }
        _ => String::new(),
    }
}

impl<'a, R: Read + Seek> Image<'a, R> {
    /// The image `r` (`len` bytes) is, and its root folder; none for no UDF.
    pub(crate) fn open(r: &'a mut R, len: u64) -> io::Result<Option<(Self, Entry)>> {
        let mut image = Image { r, len, window: (0, vec![]), parts: vec![] };
        let Some(set) = image.volume()? else { return Ok(None) };
        let set = image.block(set)?;
        let Some((_, root)) = long(&set, 400).filter(|_| tag(&set) == Some(FILE_SET)) else { return Ok(None) };
        let root = image.entry(root, String::new())?;
        Ok(root.map(|root| (image, root)))
    }

    /// Reads which partitions there are: where the set of files is.
    fn volume(&mut self) -> io::Result<Option<At>> {
        let anchor = self.bytes(ANCHOR * BLOCK, BLOCK)?;
        let Some(from) = le32(&anchor, 20).filter(|_| tag(&anchor) == Some(ANCHOR_TAG)) else { return Ok(None) };
        let blocks = u64::from(le32(&anchor, 16).unwrap_or_default()) / BLOCK;
        let (mut starts, mut volume) = (vec![], None);
        for n in 0..blocks.min(VOLUME_BLOCKS) {
            let said = self.bytes((u64::from(from) + n) * BLOCK, BLOCK)?;
            match tag(&said) {
                Some(PARTITION) => starts.extend(le16(&said, 22).zip(le32(&said, 188))),
                Some(VOLUME) => volume = Some(said),
                Some(VOLUME_END) | None => break,
                _ => {}
            }
        }
        let Some(volume) = volume.filter(|v| le32(v, 212).map(u64::from) == Some(BLOCK)) else { return Ok(None) };
        self.partitions(&volume, &starts)?;
        Ok(long(&volume, 248).map(|(_, at)| at))
    }

    /// Each partition the volume maps, in the order addresses name them.
    fn partitions(&mut self, volume: &[u8], starts: &[(u16, u32)]) -> io::Result<()> {
        let start = |number| starts.iter().find(|(n, _)| Some(*n) == number).map(|(_, at)| u64::from(*at));
        let mut at = 440;
        for _ in 0..le32(volume, 268).unwrap_or_default() {
            let Some([kind, size]) = volume.get(at..at + 2).and_then(|b| b.first_chunk()).copied() else { break };
            let map = volume.get(at..at + usize::from(size)).unwrap_or_default();
            let plain = Part::Plain(start(le16(map, if kind == 1 { 4 } else { 38 })).unwrap_or(u64::MAX));
            let part = if map.get(5..28) == Some(b"*UDF Metadata Partition") {
                // Its file is in the partition it's part of, which is read
                // as this one until that's known.
                self.parts.push(plain);
                let own = (self.parts.len() - 1, le32(map, 40).unwrap_or(u32::MAX));
                let file = self.entry(own, String::new())?;
                self.parts.pop();
                self.within(file, start(le16(map, 38)).unwrap_or(u64::MAX))
            } else {
                plain
            };
            self.parts.push(part);
            at += usize::from(size).max(1);
        }
        Ok(())
    }

    /// The partition that is `file`, of the one starting at `start`.
    fn within(&self, file: Option<Entry>, start: u64) -> Part {
        let plain = self.parts.iter().position(|p| matches!(p, Part::Plain(at) if *at == start));
        let extents = file.map(|f| f.extents).unwrap_or_default();
        let of = plain.unwrap_or(usize::MAX);
        Part::Within(extents.into_iter().map(|e| Extent { part: of, ..e }).collect())
    }

    /// `n` bytes at `at` of the image, or what there is of them.
    fn bytes(&mut self, at: u64, n: u64) -> io::Result<Vec<u8>> {
        if n >= WINDOW {
            return read_at(self.r, at, n, self.len);
        }
        let held = |(from, b): &(u64, Vec<u8>)| {
            let start = usize::try_from(at.checked_sub(*from)?).ok()?;
            Some(b.get(start..start.checked_add(n as usize)?)?.to_vec())
        };
        if let Some(bytes) = held(&self.window) {
            return Ok(bytes);
        }
        self.window = (at, read_at(self.r, at, WINDOW, self.len)?);
        Ok(self.window.1[..self.window.1.len().min(n as usize)].to_vec())
    }

    fn block(&mut self, (part, block): At) -> io::Result<Vec<u8>> {
        self.part(part, u64::from(block) * BLOCK, BLOCK)
    }

    /// `n` bytes at `at` of partition `part`.
    fn part(&mut self, part: usize, at: u64, n: u64) -> io::Result<Vec<u8>> {
        match self.parts.get(part) {
            Some(Part::Plain(start)) => match start.checked_mul(BLOCK).and_then(|s| s.checked_add(at)) {
                Some(at) => self.bytes(at, n),
                None => Ok(vec![]),
            },
            Some(Part::Within(extents)) => {
                // Only ever in a plain one, or this would never end.
                let plain = |e: &Extent| matches!(self.parts.get(e.part), Some(Part::Plain(_)));
                if !extents.iter().all(plain) {
                    return Ok(vec![]);
                }
                let extents = extents.clone();
                self.gather(&extents, at, n)
            }
            None => Ok(vec![]),
        }
    }

    /// `n` bytes at `at` of what `extents` hold, one after the other; fewer
    /// where they end.
    fn gather(&mut self, extents: &[Extent], mut at: u64, n: u64) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        for e in extents {
            if at >= e.len {
                at -= e.len;
                continue;
            }
            let want = (e.len - at).min(n - out.len() as u64);
            if e.there {
                let got = self.part(e.part, u64::from(e.block) * BLOCK + at, want)?;
                let short = (got.len() as u64) < want;
                out.extend(got);
                if short {
                    break;
                }
            } else {
                out.resize(out.len() + want as usize, 0);
            }
            at = 0;
            if out.len() as u64 >= n {
                break;
            }
        }
        Ok(out)
    }

    /// The file or folder whose entry is `at`.
    fn entry(&mut self, at: At, name: String) -> io::Result<Option<Entry>> {
        let b = self.block(at)?;
        let lengths = match tag(&b) {
            Some(FILE) => 168,
            Some(FILE_EXTENDED) => 208,
            _ => return Ok(None),
        };
        let (Some(len), Some(flags), Some(before), Some(size)) =
            (le64(&b, 56), le16(&b, 34), le32(&b, lengths), le32(&b, lengths + 4))
        else {
            return Ok(None);
        };
        let from = lengths + 8 + before as usize;
        let list = b.get(from..(from + size as usize).min(b.len())).unwrap_or_default().to_vec();
        if flags & 7 == 3 {
            return Ok(Some(Entry { name, len, extents: vec![], held: Some(list) }));
        }
        let extents = self.extents(list, flags & 7 == 1, at.0)?;
        Ok(Some(Entry { name, len, extents, held: None }))
    }

    /// The extents `list` names, and those it goes on to: `far`, each says
    /// its partition; else they're in `part`.
    fn extents(&mut self, mut list: Vec<u8>, far: bool, part: usize) -> io::Result<Vec<Extent>> {
        let mut out = vec![];
        for _ in 0..CHAIN_MAX {
            let mut more = None;
            for b in list.chunks_exact(if far { 16 } else { 8 }) {
                let (Some(size), Some(block)) = (le32(b, 0), le32(b, 4)) else { break };
                let part = if far { le16(b, 8).unwrap_or_default().into() } else { part };
                match (size >> 30, size & 0x3FFF_FFFF) {
                    (_, 0) => break,
                    (3, _) => more = Some((part, block)),
                    (kind, len) => out.push(Extent { part, block, len: len.into(), there: kind == 0 }),
                }
            }
            let Some(at) = more.filter(|_| out.len() < EXTENTS_MAX) else { break };
            let next = self.block(at)?;
            let Some(size) = le32(&next, 20).filter(|_| tag(&next) == Some(MORE_EXTENTS)) else { break };
            list = next.get(24..(24 + size as usize).min(next.len())).unwrap_or_default().to_vec();
        }
        Ok(out)
    }

    /// `n` bytes at `at` of `file`, or what there is of them.
    pub(crate) fn read(&mut self, file: &Entry, at: u64, n: u64) -> io::Result<Vec<u8>> {
        let n = n.min(file.len.saturating_sub(at));
        match &file.held {
            Some(held) => Ok(held.iter().skip(at as usize).take(n as usize).copied().collect()),
            None => self.gather(&file.extents, at, n),
        }
    }

    /// What's in `folder`, by name; one deleted, and its own parent, aside.
    fn lines(&mut self, folder: &Entry) -> io::Result<Vec<(String, At)>> {
        let b = self.read(folder, 0, folder.len.min(FOLDER_MAX))?;
        let (mut out, mut at) = (vec![], 0);
        while tag(b.get(at..).unwrap_or_default()) == Some(NAMED) {
            let (Some(kind), Some(named), Some((_, entry)), Some(skip)) =
                (b.get(at + 18), b.get(at + 19), long(&b, at + 20), le16(&b, at + 36))
            else {
                break;
            };
            let from = at + 38 + usize::from(skip);
            let to = from + usize::from(*named);
            if kind & 0x0C == 0 {
                out.push((text(b.get(from..to).unwrap_or_default()), entry));
            }
            at = to.next_multiple_of(4);
        }
        Ok(out)
    }

    /// The file or folder of `folder` called `name`, in any case.
    pub(crate) fn find(&mut self, folder: &Entry, name: &str) -> io::Result<Option<Entry>> {
        let found = self.lines(folder)?.into_iter().find(|(n, _)| n.eq_ignore_ascii_case(name));
        found.map_or(Ok(None), |(name, at)| self.entry(at, name))
    }

    /// The files of `folder` whose name is `wanted`.
    pub(crate) fn files(&mut self, folder: &Entry, wanted: fn(&str) -> bool) -> io::Result<Vec<Entry>> {
        let mut out = vec![];
        for (name, at) in self.lines(folder)?.into_iter().filter(|(n, _)| wanted(n)) {
            out.extend(self.entry(at, name)?);
        }
        Ok(out)
    }
}
