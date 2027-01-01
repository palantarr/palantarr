//! A RAR's (`.rar`, `.cbr`) entries, from its headers: RAR4 (1.5 to 4.x) and
//! RAR5. Each header is read and the data after it skipped. A small
//! `ComicInfo.xml` is read stored or compressed (RAR 2.x to 5, by `compcol`);
//! in a solid archive only when it and everything before it in its solid
//! stream are small, as a 7z's. Encrypted headers say nothing; a header whose
//! CRC doesn't hold ends the listing.

use std::io::{self, Read, Seek};

use compcol::{Decoder, Status};

use crate::archive::{Archive, Entry, SMALL_MAX, comic_info, is_comic_info};
use crate::bytes::{le16, le32};
use crate::read_at;

pub(crate) const RAR4: &[u8] = b"Rar!\x1a\x07\x00";
pub(crate) const RAR5: &[u8] = b"Rar!\x1a\x07\x01\x00";

/// The most of one header read: RAR5's own limit.
const HEADER_MAX: u64 = 2 * 1024 * 1024;
/// The largest PPMd model a RAR 3.x stream may ask for: in a WebAssembly
/// component, what [`crate::ENTRY_MAX`] leaves.
const PPMD_MAX: usize = if cfg!(target_arch = "wasm32") { 16 << 20 } else { 64 << 20 };

/// How an entry's bytes are packed: stored, or by which RAR algorithm.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Codec {
    Stored,
    Rar2,
    Rar3,
    Rar5,
}

/// An entry's packed bytes: where, how many, and what they unpack to.
#[derive(Clone, Copy)]
struct Packed {
    at: u64,
    packed: u64,
    size: u64,
    codec: Codec,
}

/// An entry that can be unpacked: its bytes, and whether it continues the
/// solid stream of the entries before it.
struct Readable {
    packed: Packed,
    solid: bool,
}

/// What's listed so far, the solid stream so far, and the run of packed
/// entries a `ComicInfo.xml` or requested target unpacks from (itself last).
struct Listing {
    archive: Archive,
    /// The entries since the one that started the current stream, while
    /// each could be unpacked and all fit within `max_bytes`.
    stream: Option<Vec<Packed>>,
    comic: Option<(Vec<Packed>, Option<u32>)>,
    target: Option<String>,
    target_run: Option<(Vec<Packed>, Option<u32>)>,
    max_bytes: u64,
}

impl Listing {
    fn for_archive() -> Self {
        Self {
            archive: Archive::default(),
            stream: None,
            comic: None,
            target: None,
            target_run: None,
            max_bytes: SMALL_MAX as u64,
        }
    }

    fn for_entry(name: &str, max_bytes: u64) -> Self {
        Self {
            archive: Archive::default(),
            stream: None,
            comic: None,
            target: Some(name.to_owned()),
            target_run: None,
            max_bytes,
        }
    }

    fn push(&mut self, name: String, size: u64, crc32: Option<u32>, readable: Option<Readable>) {
        let limit = self.max_bytes;
        self.stream = match readable {
            Some(r) if r.solid && r.packed.codec != Codec::Stored => self.stream.take().map(|mut run| {
                run.push(r.packed);
                run
            }),
            Some(r) => Some(vec![r.packed]),
            None => None,
        }
        .filter(|run| fits(run, limit));
        if self.target.is_none() && self.comic.is_none() && is_comic_info(&name) {
            self.comic = self.stream.clone().map(|run| (run, crc32));
        }
        if self.target_run.is_none() && self.target.as_deref() == Some(name.as_str()) {
            self.target_run = self.stream.clone().map(|run| (run, crc32));
        }
        self.archive.entries.push(Entry { name, size, crc32 });
    }

    fn finish<R: Read + Seek>(mut self, r: &mut R, len: u64) -> io::Result<Archive> {
        if let Some((run, crc)) = self.comic {
            let xml = unpacked(r, &run, len)?.filter(|b| crc.is_none_or(|c| crc32fast::hash(b) == c));
            self.archive.comic_info = xml.map(|xml| comic_info(&String::from_utf8_lossy(&xml)));
        }
        Ok(self.archive)
    }

    fn finish_entry<R: Read + Seek>(self, r: &mut R, len: u64) -> io::Result<Option<Vec<u8>>> {
        let Some((run, crc)) = self.target_run else { return Ok(None) };
        Ok(unpacked(r, &run, len)?.filter(|b| crc.is_none_or(|c| crc32fast::hash(b) == c)))
    }
}

/// Whether a run fits within `limit` bytes on both sides of unpacking.
fn fits(run: &[Packed], limit: u64) -> bool {
    let sum = |f: fn(&Packed) -> u64| run.iter().map(f).fold(0u64, u64::saturating_add);
    sum(|p| p.size) <= limit && sum(|p| p.packed) <= limit
}

/// The last entry of `run` unpacked, reading the run's packed bytes.
fn unpacked<R: Read + Seek>(r: &mut R, run: &[Packed], len: u64) -> io::Result<Option<Vec<u8>>> {
    let mut packed = Vec::with_capacity(run.len());
    for p in run {
        let bytes = read_at(r, p.at, p.packed, len)?;
        if bytes.len() as u64 != p.packed {
            return Ok(None);
        }
        packed.push(bytes);
    }
    Ok(unpack(run, packed))
}

/// The last entry of `run`, from each entry's packed bytes: a solid stream
/// is unpacked from its start.
fn unpack(run: &[Packed], mut packed: Vec<Vec<u8>>) -> Option<Vec<u8>> {
    let last = run.last()?;
    let sizes: Vec<usize> = run.iter().map(|p| usize::try_from(p.size).ok()).collect::<Option<_>>()?;
    if run.iter().any(|p| p.codec != last.codec) {
        return None;
    }
    match (last.codec, packed.as_mut_slice()) {
        (Codec::Stored, [bytes]) => Some(std::mem::take(bytes)),
        (Codec::Rar2, [bytes]) => drain(&mut compcol::rar2::Decoder::with_unpack_size(last.size), bytes, sizes[0]),
        (Codec::Rar3, _) => {
            let mut d =
                compcol::rar3::Decoder::with_unpack_size(run[0].size).with_solid().with_max_ppmd_memory(PPMD_MAX);
            let mut out = None;
            for (i, (bytes, &size)) in packed.iter().zip(&sizes).enumerate() {
                if i > 0 {
                    d.begin_solid_member(size as u64).ok()?;
                }
                out = Some(drain(&mut d, bytes, size)?);
            }
            out
        }
        (Codec::Rar5, _) => {
            let total: usize = sizes.iter().sum();
            let mut d = compcol::rar5::Decoder::with_unpack_size(total as u64);
            let mut start = 0;
            for &size in &sizes {
                d.add_file_boundary(start as u64);
                start += size;
            }
            let mut one = std::mem::take(packed.first_mut()?);
            one.reserve_exact(packed.iter().map(Vec::len).sum());
            for bytes in packed.drain(1..) {
                one.extend(bytes);
            }
            let mut all = drain(&mut d, &one, total)?;
            all.drain(..total - sizes.last()?);
            Some(all)
        }
        _ => None,
    }
}

/// `size` bytes decoded from `input`, to the decoder's end of stream.
fn drain<D: Decoder>(d: &mut D, input: &[u8], size: usize) -> Option<Vec<u8>> {
    let mut out = vec![0; size];
    let (mut read, mut written) = (0, 0);
    loop {
        let rest = input.get(read..).unwrap_or_default();
        let into = out.get_mut(written..).unwrap_or_default();
        let (p, status) = if rest.is_empty() { d.finish(into) } else { d.decode(rest, into) }.ok()?;
        (read, written) = (read + p.consumed, written + p.written);
        if status == Status::StreamEnd || (p.consumed == 0 && p.written == 0) {
            break;
        }
    }
    (written == size).then_some(out)
}

// ── RAR4 ────────────────────────────────────────────────────────────────────

const MAIN: u8 = 0x73;
const FILE: u8 = 0x74;
/// A comment as RAR 2 kept it.
const COMMENT: u8 = 0x75;
const SERVICE: u8 = 0x7A;
const END: u8 = 0x7B;

/// A main header's flag: every header after it is encrypted.
const MAIN_ENCRYPTED: u16 = 0x0080;
const SPLIT_BEFORE: u16 = 0x0001;
const SPLIT_AFTER: u16 = 0x0002;
const ENCRYPTED: u16 = 0x0004;
const LARGE: u16 = 0x0100;
const UNICODE: u16 = 0x0200;
const DIRECTORY: u16 = 0x00E0;
/// A block's flag: a 32-bit data size follows its header's size.
const LONG_BLOCK: u16 = 0x8000;
const SOLID: u16 = 0x0010;
const METHOD_STORE: u8 = 0x30;

/// A RAR4's entries, `r` past its marker.
pub(crate) fn v4<R: Read + Seek>(r: &mut R, len: u64) -> io::Result<Archive> {
    let mut list = Listing::for_archive();
    walk_v4(r, len, &mut list)?;
    list.finish(r, len)
}

/// One named entry unpacked from a RAR4 archive.
pub(crate) fn entry_v4<R: Read + Seek>(r: &mut R, len: u64, name: &str, max_bytes: u64) -> io::Result<Option<Vec<u8>>> {
    let mut list = Listing::for_entry(name, max_bytes);
    walk_v4(r, len, &mut list)?;
    list.finish_entry(r, len)
}

/// Whether `h`, a header at `at`, is one: what isn't is followed no further,
/// or a damaged archive is read through to its end. Its CRC is the low half
/// of the CRC-32 of what follows it; an old comment's covers its fields, not
/// its text. The main header, whose CRC covers what its version had, is
/// known by its place.
fn sound4(kind: u8, h: &[u8], crc: u16, at: u64) -> bool {
    let covered = match kind {
        MAIN => return at == RAR4.len() as u64,
        COMMENT => h.get(2..13),
        _ => h.get(2..),
    };
    covered.is_some_and(|b| crc32fast::hash(b) as u16 == crc)
}

fn walk_v4<R: Read + Seek>(r: &mut R, len: u64, list: &mut Listing) -> io::Result<()> {
    let mut at = RAR4.len() as u64;
    loop {
        let head = read_at(r, at, 7, len)?;
        let (Some(crc), Some(&kind), Some(flags), Some(size)) =
            (le16(&head, 0), head.get(2), le16(&head, 3), le16(&head, 5).map(u64::from))
        else {
            break;
        };
        if size < 7 {
            break;
        }
        let h = read_at(r, at, size, len)?;
        if (h.len() as u64) < size {
            break;
        }
        if !sound4(kind, &h, crc, at) {
            break;
        }
        let large = matches!(kind, FILE | SERVICE) && flags & LARGE != 0;
        let high = |at| if large { le32(&h, at).map_or(0, u64::from) << 32 } else { 0 };
        let data = if matches!(kind, FILE | SERVICE) || flags & LONG_BLOCK != 0 {
            le32(&h, 7).map_or(0, u64::from) + high(32)
        } else {
            0
        };
        match kind {
            MAIN if flags & MAIN_ENCRYPTED != 0 => return Ok(()),
            FILE if flags & DIRECTORY != DIRECTORY && flags & SPLIT_BEFORE == 0 => {
                let (Some(unpacked), Some(file_crc), Some(&method), Some(name_len)) =
                    (le32(&h, 11), le32(&h, 16), h.get(25), le16(&h, 26))
                else {
                    break;
                };
                let name_at = if large { 40 } else { 32 };
                let Some(raw) = h.get(name_at..name_at + usize::from(name_len)) else { break };
                let split = flags & SPLIT_AFTER != 0;
                let size_unpacked = u64::from(unpacked) + high(36);
                let codec = match (method, h.get(24)) {
                    (METHOD_STORE, _) => Some(Codec::Stored),
                    (_, Some(20 | 26)) => Some(Codec::Rar2),
                    (_, Some(29 | 36)) => Some(Codec::Rar3),
                    _ => None,
                };
                let readable = codec.filter(|_| flags & (SPLIT_AFTER | ENCRYPTED) == 0).map(|codec| Readable {
                    packed: Packed { at: at + size, packed: data, size: size_unpacked, codec },
                    solid: flags & SOLID != 0,
                });
                list.push(
                    name4(raw, flags & UNICODE != 0).replace('\\', "/"),
                    size_unpacked,
                    (!split).then_some(file_crc),
                    readable,
                );
            }
            END => break,
            _ => {}
        }
        let Some(next) = at.checked_add(size).and_then(|a| a.checked_add(data)) else { break };
        at = next;
    }
    Ok(())
}

/// A RAR4 name: without its unicode flag, as written; with it, the ASCII
/// name, a zero, and RAR's encoding of the UTF-16 name against it (or,
/// without the zero, UTF-8).
fn name4(raw: &[u8], unicode: bool) -> String {
    let Some(zero) = raw.iter().position(|b| *b == 0).filter(|_| unicode) else {
        return String::from_utf8_lossy(raw).into_owned();
    };
    let (ascii, enc) = (&raw[..zero], &raw[zero + 1..]);
    let mut out: Vec<u16> = Vec::with_capacity(ascii.len());
    let mut at = 0;
    let mut next = || {
        let b = enc.get(at).copied();
        at += 1;
        b
    };
    let Some(high) = next() else { return String::from_utf8_lossy(ascii).into_owned() };
    let high = u16::from(high) << 8;
    let (mut flags, mut bits) = (0u8, 0);
    'decode: loop {
        if bits == 0 {
            let Some(f) = next() else { break };
            (flags, bits) = (f, 8);
        }
        match flags >> 6 {
            0 => {
                let Some(b) = next() else { break };
                out.push(u16::from(b));
            }
            1 => {
                let Some(b) = next() else { break };
                out.push(u16::from(b) + high);
            }
            2 => {
                let (Some(lo), Some(hi)) = (next(), next()) else { break };
                out.push(u16::from_le_bytes([lo, hi]));
            }
            _ => {
                let Some(n) = next() else { break };
                if n & 0x80 != 0 {
                    let Some(correction) = next() else { break };
                    for _ in 0..(n & 0x7F) + 2 {
                        let Some(&a) = ascii.get(out.len()) else { break 'decode };
                        out.push(u16::from(a.wrapping_add(correction)) + high);
                    }
                } else {
                    for _ in 0..n + 2 {
                        let Some(&a) = ascii.get(out.len()) else { break 'decode };
                        out.push(u16::from(a));
                    }
                }
            }
        }
        flags <<= 2;
        bits -= 2;
    }
    String::from_utf16_lossy(&out)
}

// ── RAR5 ────────────────────────────────────────────────────────────────────

const HEAD_FILE: u64 = 2;
const HEAD_ENCRYPTION: u64 = 4;
const HEAD_END: u64 = 5;

const HAS_EXTRA: u64 = 0x01;
const HAS_DATA: u64 = 0x02;
const CONTINUED_FROM: u64 = 0x08;
const CONTINUES_IN: u64 = 0x10;

const FILE_DIRECTORY: u64 = 0x01;
const FILE_MTIME: u64 = 0x02;
const FILE_CRC: u64 = 0x04;
/// An extra record: the file is encrypted.
const EXTRA_ENCRYPTION: u64 = 0x01;

/// A RAR5 variable-length integer at `*at`, moving past it.
fn vint(b: &[u8], at: &mut usize) -> Option<u64> {
    let mut v = 0u64;
    for i in 0..10 {
        let byte = *b.get(*at + i)?;
        v |= u64::from(byte & 0x7F) << (7 * i);
        if byte & 0x80 == 0 {
            *at += i + 1;
            return Some(v);
        }
    }
    None
}

/// A RAR5's entries, `r` past its signature.
pub(crate) fn v5<R: Read + Seek>(r: &mut R, len: u64) -> io::Result<Archive> {
    let mut list = Listing::for_archive();
    walk_v5(r, len, &mut list)?;
    list.finish(r, len)
}

/// One named entry unpacked from a RAR5 archive.
pub(crate) fn entry_v5<R: Read + Seek>(r: &mut R, len: u64, name: &str, max_bytes: u64) -> io::Result<Option<Vec<u8>>> {
    let mut list = Listing::for_entry(name, max_bytes);
    walk_v5(r, len, &mut list)?;
    list.finish_entry(r, len)
}

fn walk_v5<R: Read + Seek>(r: &mut R, len: u64, list: &mut Listing) -> io::Result<()> {
    let mut at = RAR5.len() as u64;
    loop {
        let pre = read_at(r, at, 4 + 10, len)?;
        let mut p = 4;
        let (Some(crc), Some(size)) = (le32(&pre, 0), vint(&pre, &mut p)) else { break };
        if size == 0 || size > HEADER_MAX {
            break;
        }
        let start = at + p as u64;
        let h = read_at(r, start, size, len)?;
        if (h.len() as u64) < size {
            break;
        }
        let mut hasher = crc32fast::Hasher::new();
        hasher.update(&pre[4..p]);
        hasher.update(&h);
        if hasher.finalize() != crc {
            break;
        }
        let Some(block) = block5(&h) else { break };
        match block.kind {
            HEAD_ENCRYPTION => return Ok(()),
            HEAD_END => break,
            HEAD_FILE if block.flags & CONTINUED_FROM == 0 => {
                let Some(f) = file5(&h, block.fields, block.extra) else { break };
                if f.flags & FILE_DIRECTORY == 0 {
                    let split = block.flags & CONTINUES_IN != 0;
                    let codec = match (f.method, f.version) {
                        (0, _) => (f.size == block.data).then_some(Codec::Stored),
                        (_, 0) => Some(Codec::Rar5),
                        _ => None,
                    };
                    let readable = codec.filter(|_| !f.encrypted && !split).map(|codec| Readable {
                        packed: Packed { at: start + size, packed: block.data, size: f.size, codec },
                        solid: f.solid,
                    });
                    list.push(f.name.replace('\\', "/"), f.size, f.crc.filter(|_| !split), readable);
                }
            }
            _ => {}
        }
        let Some(next) = start.checked_add(size).and_then(|a| a.checked_add(block.data)) else { break };
        at = next;
    }
    Ok(())
}

/// A RAR5 header's common fields.
struct Block {
    kind: u64,
    flags: u64,
    /// Its data's size, after the header.
    data: u64,
    /// Where its type's own fields start.
    fields: usize,
    /// Its extra area, at its end.
    extra: std::ops::Range<usize>,
}

fn block5(h: &[u8]) -> Option<Block> {
    let mut p = 0;
    let kind = vint(h, &mut p)?;
    let flags = vint(h, &mut p)?;
    let extra = if flags & HAS_EXTRA != 0 { vint(h, &mut p)? } else { 0 };
    let data = if flags & HAS_DATA != 0 { vint(h, &mut p)? } else { 0 };
    let extra_at = h.len().checked_sub(usize::try_from(extra).ok()?)?;
    Some(Block { kind, flags, data, fields: p, extra: extra_at..h.len() })
}

struct File5 {
    flags: u64,
    size: u64,
    crc: Option<u32>,
    /// Its compression: the algorithm's version, whether it continues the
    /// solid stream, and the method (0 stored).
    version: u64,
    solid: bool,
    method: u64,
    name: String,
    encrypted: bool,
}

fn file5(h: &[u8], mut p: usize, extra: std::ops::Range<usize>) -> Option<File5> {
    let flags = vint(h, &mut p)?;
    let size = vint(h, &mut p)?;
    let _attributes = vint(h, &mut p)?;
    if flags & FILE_MTIME != 0 {
        p += 4;
    }
    let crc = if flags & FILE_CRC != 0 {
        let c = le32(h, p)?;
        p += 4;
        Some(c)
    } else {
        None
    };
    let compression = vint(h, &mut p)?;
    let _host = vint(h, &mut p)?;
    let name_len = usize::try_from(vint(h, &mut p)?).ok()?;
    let name = String::from_utf8_lossy(h.get(p..p.checked_add(name_len)?)?).into_owned();
    // Each extra record: its size (of its type and data), its type, its data.
    let extra = h.get(extra)?;
    let (mut at, mut encrypted) = (0, false);
    while at < extra.len() {
        let Some(len) = vint(extra, &mut at) else { break };
        let body = at;
        let Some(kind) = vint(extra, &mut at) else { break };
        encrypted |= kind == EXTRA_ENCRYPTION;
        let Some(next) = usize::try_from(len).ok().and_then(|l| body.checked_add(l)) else { break };
        at = next;
    }
    Some(File5 {
        flags,
        size,
        crc,
        version: compression & 0x3F,
        solid: compression & 0x40 != 0,
        method: (compression >> 7) & 7,
        name,
        encrypted,
    })
}
