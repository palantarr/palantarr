//! Disc images: what's in their first sectors and their file system says
//! which system boots them, however the image is kept.

use std::io::{self, Read, Seek};

use crate::cartridge::{console_disc, of_two};
use crate::chd::{self, Chd};
use crate::header::{For, Header};
use crate::source::{Source, le};

/// A sector's own bytes.
pub const SECTOR: usize = 2048;
/// A raw sector: those, with what's read before and after them.
pub const RAW: usize = 2352;
const SYNC: [u8; 12] = [0, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0];
/// The most of a root directory read, in sectors.
const ROOT_MAX: u64 = 32;

const PLAIN: &[&str] = &["iso", "img", "bin", "gcm"];
const RAW_FORMATS: &[&str] = &["bin", "img", "iso", "raw"];

/// A disc whose sectors can be read one at a time.
pub trait Sectors {
    /// Sector `n`'s [`SECTOR`] bytes; none where there's none.
    fn sector(&mut self, n: u64) -> io::Result<Option<Vec<u8>>>;
}

/// The data in a raw sector, whichever its mode.
pub fn data_of(raw: &[u8]) -> Option<Vec<u8>> {
    let from = if *raw.get(15)? == 2 { 24 } else { 16 };
    raw.get(from..from + SECTOR).map(<[u8]>::to_vec)
}

/// An image that's the sectors one after another.
struct Flat<'a, R> {
    src: &'a mut Source<R>,
    /// From one to the next.
    every: usize,
}

impl<R: Read + Seek> Sectors for Flat<'_, R> {
    fn sector(&mut self, n: u64) -> io::Result<Option<Vec<u8>>> {
        let Some(at) = n.checked_mul(self.every as u64) else { return Ok(None) };
        if self.every == SECTOR {
            return Ok(Some(self.src.at(at, SECTOR)?).filter(|s| s.len() == SECTOR));
        }
        Ok(data_of(&self.src.at(at, RAW)?))
    }
}

/// A CSO: each block deflated by itself, or kept as it is.
struct Cso<'a, R> {
    src: &'a mut Source<R>,
    shift: u8,
}

impl<R: Read + Seek> Sectors for Cso<'_, R> {
    fn sector(&mut self, n: u64) -> io::Result<Option<Vec<u8>>> {
        let Some(index) = n.checked_mul(4).and_then(|n| n.checked_add(0x18)) else { return Ok(None) };
        let index = self.src.at(index, 8)?;
        let (Some(from), Some(to)) = (le::<4>(&index, 0), le::<4>(&index, 4)) else { return Ok(None) };
        let place = |i: u64| (i & 0x7FFF_FFFF) << self.shift;
        let len = place(to).saturating_sub(place(from)).min(2 * SECTOR as u64) as usize;
        let block = self.src.at(place(from), len)?;
        let whole = if from >> 31 == 1 { block } else { inflated(&block, SECTOR).unwrap_or_default() };
        Ok(whole.get(..SECTOR).map(<[u8]>::to_vec))
    }
}

/// `deflated` as it was, up to `most` bytes; none for what isn't deflated.
pub fn inflated(deflated: &[u8], most: usize) -> Option<Vec<u8>> {
    miniz_oxide::inflate::decompress_to_vec_with_limit(deflated, most).ok()
}

/// What `src`, starting `head`, says as a disc's image.
pub fn read<R: Read + Seek>(src: &mut Source<R>, head: &[u8]) -> io::Result<Option<Header>> {
    if head.starts_with(b"MComprHD") {
        return compressed(src).map(Some);
    }
    if head.starts_with(b"CISO") {
        return blocks(src, head).map(Some);
    }
    if head.starts_with(b"WBFS") {
        return Ok(Some(Header::of(&["wbfs"], "wii", "a disc container's header")));
    }
    if head.starts_with(b"RVZ\x01") || head.starts_with(b"WIA\x01") {
        let formats: &[&str] = if head[0] == b'R' { &["rvz"] } else { &["wia"] };
        let kind = crate::source::be::<4>(head, 0x48).and_then(|k| k.checked_sub(1));
        return Ok(Some(of_two(kind, formats)));
    }
    if head.starts_with(&[0x01, 0xC0, 0x0B, 0xB1]) {
        return Ok(Some(of_two(le::<4>(head, 4), &["gcz"])));
    }
    if head.starts_with(&SYNC) {
        // With each sector's subcode after it, or not.
        let every = if src.is(RAW as u64, &SYNC)? { RAW } else { RAW + 96 };
        let platform = booted_by(&mut Flat { src, every })?;
        return Ok(Some(said(RAW_FORMATS, platform, "a disc's raw sectors")));
    }
    if let Some(h) = console_disc(head, PLAIN) {
        return Ok(Some(h));
    }
    let mut flat = Flat { src, every: SECTOR };
    let platform = booted_by(&mut flat)?;
    let filed = flat.sector(16)?.is_some_and(|s| is_volume(&s));
    Ok((platform.is_some() || filed).then(|| said(PLAIN, platform, "a disc's file system")))
}

/// `platform` and why, else only that it's a disc (`what`).
fn said(formats: &'static [&'static str], platform: Option<(&'static str, String)>, what: &str) -> Header {
    match platform {
        Some((platform, why)) => Header::of(formats, platform, why),
        None => Header::format(formats, For::Unsaid, what),
    }
}

/// Two formats are called CISO: one of blocks deflated, one of blocks left
/// out where they're empty.
fn blocks<R: Read + Seek>(src: &mut Source<R>, head: &[u8]) -> io::Result<Header> {
    const LEFT_OUT: &[&str] = &["ciso", "cso"];
    if let Some(h) = console_disc(&src.at(0x8000, 0x20)?, LEFT_OUT) {
        return Ok(h);
    }
    let shift = head.get(21).copied().unwrap_or_default().min(16);
    let platform = booted_by(&mut Cso { src, shift })?;
    Ok(said(&["cso", "ciso"], platform, "a compressed disc's header"))
}

fn compressed<R: Read + Seek>(src: &mut Source<R>) -> io::Result<Header> {
    const CHD: &[&str] = &["chd"];
    if chd::is_gd_rom(src)? {
        return Ok(Header::of(CHD, "dreamcast", "the GD-ROM its metadata says it holds"));
    }
    let platform = match Chd::open(src)? {
        Some(mut disc) => booted_by(&mut disc)?,
        None => None,
    };
    Ok(said(CHD, platform, "a compressed disc's header"))
}

fn is_volume(sector: &[u8]) -> bool {
    sector.get(1..6) == Some(b"CD001")
}

/// The system that boots `disc`, and what says so.
pub fn booted_by(disc: &mut dyn Sectors) -> io::Result<Option<(&'static str, String)>> {
    let boot = disc.sector(0)?.unwrap_or_default();
    let named = [
        (&b"SEGA SEGASATURN "[..], "saturn"),
        (b"SEGA SEGAKATANA ", "dreamcast"),
        (b"SEGADISCSYSTEM", "segacd"),
        (b"\x01ZZZZZ\x01", "3do"),
    ];
    for (magic, platform) in named {
        if boot.starts_with(magic) {
            return Ok(Some((platform, "the system its first sector names".into())));
        }
    }
    let Some(volume) = disc.sector(16)?.filter(|s| is_volume(s)) else { return Ok(None) };
    let system = String::from_utf8_lossy(&volume[8..40]).trim_matches([' ', '\0']).to_owned();
    if system == "PSP GAME" {
        return Ok(Some(("psp", format!("its volume is for {system}"))));
    }
    let files = root(disc, &volume)?;
    let named = |name: &str| files.iter().find(|f| f.name == name);
    if let Some(cnf) = named("SYSTEM.CNF") {
        let text = disc.sector(cnf.at)?.unwrap_or_default();
        let text = String::from_utf8_lossy(&text);
        let boots = |key: &str| text.lines().any(|l| l.split('=').next().is_some_and(|k| k.trim() == key));
        if boots("BOOT2") {
            return Ok(Some(("ps2", "its SYSTEM.CNF boots with BOOT2".into())));
        }
        if boots("BOOT") {
            return Ok(Some(("ps1", "its SYSTEM.CNF boots with BOOT".into())));
        }
    }
    if named("PSX.EXE").is_some() {
        return Ok(Some(("ps1", "it boots PSX.EXE".into())));
    }
    Ok(None)
}

/// A file in a disc's root: its name, without its version, and its sector.
struct Found {
    name: String,
    at: u64,
}

/// The files in the root of `volume`, up to [`ROOT_MAX`] sectors of them.
fn root(disc: &mut dyn Sectors, volume: &[u8]) -> io::Result<Vec<Found>> {
    let (Some(at), Some(len)) = (le::<4>(volume, 158), le::<4>(volume, 166)) else { return Ok(vec![]) };
    let mut files = vec![];
    for n in 0..len.div_ceil(SECTOR as u64).min(ROOT_MAX) {
        let Some(sector) = disc.sector(at + n)? else { break };
        let mut rest = sector.as_slice();
        // A record never runs into the next sector: a zero ends this one.
        while let Some(size) = rest.first().map(|n| usize::from(*n)).filter(|n| *n > 33 && *n <= rest.len()) {
            let (record, after) = rest.split_at(size);
            let name = record.get(33..33 + usize::from(record[32])).unwrap_or_default();
            let name = String::from_utf8_lossy(name).to_ascii_uppercase();
            let name = name.split(';').next().unwrap_or_default().to_owned();
            files.extend(le::<4>(record, 2).map(|at| Found { name, at }));
            rest = after;
        }
    }
    Ok(files)
}
