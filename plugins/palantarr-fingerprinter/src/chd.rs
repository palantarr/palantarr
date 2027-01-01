//! A CHD's sectors: its map read, and the hunks asked for unpacked where
//! they're kept as they are, deflated or LZMA. One packed another way
//! (FLAC, Huffman, Zstandard), or of a version before 5, isn't read: its
//! metadata still says what kind of disc it is.

use std::io::{self, Read, Seek};

use crate::disc::{RAW, SECTOR, Sectors, data_of, inflated};
use crate::source::{Source, be};

/// A CD's frame in a hunk: a raw sector and its subcode.
const FRAME: usize = RAW + 96;
const HUNK_MAX: u64 = 1 << 20;
const MAP_MAX: u64 = 1 << 24;
/// The most hunks mapped: a dual-layer DVD's, twice over.
const HUNKS_MAX: u64 = 1 << 22;
/// The most of its metadata followed.
const METADATA_MAX: usize = 256;

/// Whether its metadata says it holds a GD-ROM.
pub fn is_gd_rom<R: Read + Seek>(src: &mut Source<R>) -> io::Result<bool> {
    let head = src.at(0, 124)?;
    let from = match be::<4>(&head, 12) {
        Some(5) => be::<8>(&head, 48),
        Some(3 | 4) => be::<8>(&head, 36),
        _ => None,
    };
    let mut at = from.unwrap_or_default();
    for _ in 0..METADATA_MAX {
        let entry = if at == 0 { vec![] } else { src.at(at, 16)? };
        let (Some(tag), Some(next)) = (entry.get(..4), be::<8>(&entry, 8)) else { break };
        if tag == b"CHGD" || tag == b"CHGT" {
            return Ok(true);
        }
        at = next;
    }
    Ok(false)
}

/// Where a hunk is, and how it's packed.
#[derive(Clone, Copy, Debug)]
enum Hunk {
    /// By the codec of this number, `len` bytes at `at`.
    Packed {
        codec: usize,
        at: u64,
        len: usize,
    },
    Plain {
        at: u64,
    },
    /// The same as hunk `n`.
    Same {
        n: u64,
    },
    /// Another file's, or none.
    Elsewhere,
}

pub struct Chd<'a, R> {
    src: &'a mut Source<R>,
    codecs: [[u8; 4]; 4],
    hunk_bytes: usize,
    /// A CD's frame, or a DVD's sector.
    unit: usize,
    map: Vec<Hunk>,
    /// The hunk read last: a directory's sectors are beside each other.
    last: Option<(u64, Vec<u8>)>,
}

impl<'a, R: Read + Seek> Chd<'a, R> {
    /// `src` as a disc; none for one this doesn't read.
    pub fn open(src: &'a mut Source<R>) -> io::Result<Option<Self>> {
        let head = src.at(0, 124)?;
        let number = |at| be::<8>(&head, at).unwrap_or_default();
        let (hunk, unit) = (be::<4>(&head, 56).unwrap_or_default(), be::<4>(&head, 60).unwrap_or_default() as usize);
        let whole = unit > 0 && hunk > 0 && hunk <= HUNK_MAX && hunk % unit as u64 == 0;
        if be::<4>(&head, 12) != Some(5) || !whole || ![FRAME, SECTOR].contains(&unit) {
            return Ok(None);
        }
        let mut codecs = [[0; 4]; 4];
        for (codec, tag) in codecs.iter_mut().zip(head[16..32].chunks(4)) {
            codec.copy_from_slice(tag);
        }
        let hunks = number(32).div_ceil(hunk);
        if hunks > HUNKS_MAX {
            return Ok(None);
        }
        let hunk_bytes = hunk as usize;
        let map = match codecs[0] == [0; 4] {
            true => plain_map(src, number(40), hunks, hunk)?,
            false => packed_map(src, number(40), hunks, hunk)?,
        };
        Ok(map.map(|map| Chd { src, codecs, hunk_bytes, unit, map, last: None }))
    }

    /// Hunk `n` unpacked; none for one this can't.
    fn hunk(&mut self, n: u64) -> io::Result<Option<Vec<u8>>> {
        let mut at = self.map.get(n as usize).copied();
        // A hunk the same as another's is as one before it: a few steps.
        for _ in 0..8 {
            let Some(Hunk::Same { n }) = at else { break };
            at = self.map.get(n as usize).copied();
        }
        Ok(match at {
            Some(Hunk::Plain { at }) => Some(self.src.at(at, self.hunk_bytes)?),
            Some(Hunk::Packed { codec, at, len }) => {
                let packed = self.src.at(at, len)?;
                unpacked(self.codecs[codec], &packed, self.hunk_bytes)
            }
            _ => None,
        })
    }
}

impl<R: Read + Seek> Sectors for Chd<'_, R> {
    fn sector(&mut self, n: u64) -> io::Result<Option<Vec<u8>>> {
        let each = (self.hunk_bytes / self.unit) as u64;
        let (hunk, within) = (n / each, (n % each) as usize * self.unit);
        if self.last.as_ref().is_none_or(|(had, _)| *had != hunk) {
            self.last = self.hunk(hunk)?.map(|bytes| (hunk, bytes));
        }
        let Some(unit) = self.last.as_ref().and_then(|(_, b)| b.get(within..within + self.unit)) else {
            return Ok(None);
        };
        // A CD's track of plain sectors is kept at the front of each frame.
        let raw = self.unit == FRAME && unit[1..11] == [0xFF; 10];
        let bare = || unit.get(..SECTOR).map(<[u8]>::to_vec);
        Ok(if raw { data_of(&unit[..RAW]) } else { bare() })
    }
}

/// `packed` by `codec` as the hunk it was. A CD's codecs pack its sectors
/// apart from their subcode, which is left out here, and drop the sync a
/// flag says to put back.
fn unpacked(codec: [u8; 4], packed: &[u8], hunk: usize) -> Option<Vec<u8>> {
    let plain = |kind: &[u8], from: &[u8], most: usize| match kind {
        b"zl" => inflated(from, most),
        b"lz" => lzma(from, most),
        _ => None,
    };
    match &codec {
        b"zlib" | b"lzma" => plain(&codec[..2], packed, hunk),
        b"cdzl" | b"cdlz" => {
            let frames = hunk / FRAME;
            let flags = frames.div_ceil(8);
            let wide = if hunk < 65536 { 2 } else { 3 };
            let len = match wide {
                2 => be::<2>(packed, flags)?,
                _ => be::<3>(packed, flags)?,
            } as usize;
            let from = packed.get(flags + wide..)?;
            let sectors = plain(&codec[2..], from.get(..len)?, frames * RAW)?;
            let mut out = vec![0; hunk];
            for (n, (frame, sector)) in out.chunks_mut(FRAME).zip(sectors.chunks(RAW)).enumerate() {
                frame[..sector.len()].copy_from_slice(sector);
                if packed[n / 8] & (1 << (n % 8)) != 0 {
                    frame[..12].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0]);
                }
            }
            Some(out)
        }
        _ => None,
    }
}

/// `packed` LZMA, bare: no header, its settings the format's own.
fn lzma(packed: &[u8], most: usize) -> Option<Vec<u8>> {
    let dictionary = (most as u32).next_power_of_two().max(4096);
    let r = lzma_rust2::LzmaReader::new(packed, most as u64, 3, 0, 2, dictionary, None).ok()?;
    let mut out = vec![];
    // told: none, as for a codec not known here: the disc's sectors aren't read, and it says no more than its format.
    r.take(most as u64).read_to_end(&mut out).ok()?;
    Some(out)
}

/// The map of a CHD that isn't compressed: each hunk's place, in hunks.
fn plain_map<R: Read + Seek>(src: &mut Source<R>, at: u64, hunks: u64, hunk: u64) -> io::Result<Option<Vec<Hunk>>> {
    let map = src.at(at, (hunks * 4) as usize)?;
    let places = map.as_chunks::<4>().0.iter().map(|b| u64::from(u32::from_be_bytes(*b)));
    Ok(Some(places.map(|n| if n == 0 { Hunk::Elsewhere } else { Hunk::Plain { at: n * hunk } }).collect()))
}

/// Bits, the highest first; zeros past the end.
struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn read(&mut self, n: u32) -> u64 {
        (0..n).fold(0, |out, _| {
            let byte = self.bytes.get(self.at / 8).copied().unwrap_or_default();
            let bit = byte >> (7 - self.at % 8) & 1;
            self.at += 1;
            out << 1 | u64::from(bit)
        })
    }

    fn done(&self) -> bool {
        self.at > self.bytes.len() * 8
    }
}

/// The codes a map's hunk types are written in: each type's length in bits,
/// and its code.
struct Codes([(u32, u64); 16]);

impl Codes {
    fn read(bits: &mut Bits) -> Option<Self> {
        let mut lengths = vec![];
        while lengths.len() < 16 {
            match bits.read(4) {
                1 => match bits.read(4) {
                    1 => lengths.push(1),
                    n => lengths.extend(std::iter::repeat_n(n as u32, bits.read(4) as usize + 3)),
                },
                n => lengths.push(n as u32),
            }
        }
        if lengths.len() > 16 || lengths.iter().any(|n| *n > 8) {
            return None;
        }
        // Canonical, the longest first.
        let mut codes = [(0, 0); 16];
        let mut next = 0;
        for len in (1..=8).rev() {
            for (code, _) in codes.iter_mut().zip(&lengths).filter(|(_, n)| **n == len) {
                *code = (len, next);
                next += 1;
            }
            next >>= 1;
        }
        Some(Codes(codes))
    }

    fn next(&self, bits: &mut Bits) -> Option<usize> {
        let mut said = 0;
        for len in 1..=8 {
            said = said << 1 | bits.read(1);
            if let Some(n) = self.0.iter().position(|c| *c == (len, said)) {
                return Some(n);
            }
        }
        None
    }
}

/// The map of a compressed CHD: each hunk's type in Huffman codes, runs of
/// one shortened, then each one's length or place.
fn packed_map<R: Read + Seek>(src: &mut Source<R>, at: u64, hunks: u64, hunk: u64) -> io::Result<Option<Vec<Hunk>>> {
    let head = src.at(at, 16)?;
    let (Some(len), Some(first)) = (be::<4>(&head, 0), be::<6>(&head, 4)) else { return Ok(None) };
    let [.., length_bits, same_bits, parent_bits, _] = head[..] else { return Ok(None) };
    if len > MAP_MAX || [length_bits, same_bits, parent_bits].iter().any(|n| *n > 48) {
        return Ok(None);
    }
    let packed = src.at(at + 16, len as usize)?;
    let mut bits = Bits { bytes: &packed, at: 0 };
    let Some(codes) = Codes::read(&mut bits) else { return Ok(None) };
    let Some(types) = types(&codes, &mut bits, hunks as usize) else { return Ok(None) };
    let (mut at, mut same) = (first, 0);
    let mut map = Vec::with_capacity(types.len());
    for kind in types {
        map.push(match kind {
            0..=3 => {
                let len = bits.read(length_bits.into());
                bits.at += 16;
                at += len;
                Hunk::Packed { codec: kind.into(), at: at - len, len: len as usize }
            }
            4 => {
                bits.at += 16;
                at += hunk;
                Hunk::Plain { at: at - hunk }
            }
            5 | 9 | 10 => {
                same = match kind {
                    5 => bits.read(same_bits.into()),
                    9 => same,
                    _ => same + 1,
                };
                Hunk::Same { n: same }
            }
            6 => {
                bits.read(parent_bits.into());
                Hunk::Elsewhere
            }
            _ => Hunk::Elsewhere,
        });
    }
    // One cut short says nothing sure of any hunk.
    Ok((!bits.done()).then_some(map))
}

/// The type of each of `hunks` hunks; none for a map that isn't one.
fn types(codes: &Codes, bits: &mut Bits, hunks: usize) -> Option<Vec<u8>> {
    let mut types: Vec<u8> = vec![];
    while types.len() < hunks {
        let last = types.last().copied().unwrap_or_default();
        let again = match codes.next(bits)? {
            7 => 3 + codes.next(bits)?,
            8 => {
                let high = codes.next(bits)?;
                19 + (high << 4) + codes.next(bits)?
            }
            kind => {
                types.push(kind as u8);
                continue;
            }
        };
        types.extend(std::iter::repeat_n(last, again.min(hunks - types.len())));
    }
    Some(types)
}
