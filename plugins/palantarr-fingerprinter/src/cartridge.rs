//! ROMs' and packages' headers. One a file could have by chance is held to
//! its own checksum.

use std::io::{self, Read, Seek};

use palantarr_sdk::file_tag::READ;

use crate::header::{For, Header};
use crate::source::{Source, be, le};

/// What a header at a fixed place says: where, its bytes, its formats, its
/// platform, and its name.
type Magic = (usize, &'static [u8], &'static [&'static str], &'static str, &'static str);

const MAGICS: &[Magic] = &[
    (0, b"NES\x1A", &["nes"], "nes", "an iNES header"),
    (0, b"FDS\x1A", &["fds"], "fds", "a disk image's header"),
    (0, b"\x01*NINTENDO-HVC*", &["fds"], "fds", "a disk's first block"),
    (0, &[0x80, 0x37, 0x12, 0x40], &["z64"], "n64", "a cartridge's header"),
    (0, &[0x37, 0x80, 0x40, 0x12], &["v64"], "n64", "a cartridge's header, its bytes swapped"),
    (0, &[0x40, 0x12, 0x37, 0x80], &["n64"], "n64", "a cartridge's header, its words swapped"),
    (0x100, b"NCSD", &["3ds", "cci"], "3ds", "an NCSD header"),
    (0, &[0x20, 0x20, 0, 0, 0, 0, 0, 0], &["cia"], "3ds", "a CIA header"),
    (0, b"3DSX", &["3dsx"], "3ds", "a 3DSX header"),
    (0x100, b"HEAD", &["xci"], "switch", "a cartridge image's header"),
    (0, b"PFS0", &["nsp", "nsz"], "switch", "a package's header"),
    (0x10, b"NRO0", &["nro"], "switch", "a program's header"),
    (0, b"WUX0", &["wux"], "wiiu", "a compressed disc's header"),
    (0, b"XEX2", &["xex"], "xbox360", "a program's header"),
    (0x100, b"SEGA 32X", &["32x"], "sega32x", "the system its header names"),
    (1, b"ATARI7800", &["a78"], "atari7800", "a cartridge's header"),
    (0, b"LYNX", &["lnx"], "lynx", "a cartridge's header"),
    (0, b"g GCE", &["vec"], "vectrex", "a cartridge's header"),
];

/// What `src`, starting `head`, says as a ROM or a package.
pub fn read<R: Read + Seek>(src: &mut Source<R>, head: &[u8]) -> io::Result<Option<Header>> {
    for (at, magic, formats, platform, why) in MAGICS {
        if head.get(*at..at + magic.len()) == Some(magic) {
            return Ok(Some(Header::of(formats, platform, *why)));
        }
    }
    if head.starts_with(b"\0PBP") {
        return package(src, head).map(Some);
    }
    // It may name the system it's added to.
    if src.at(0x3C0, 16)? == b"MARS CHECK MODE " {
        return Ok(Some(Header::of(&["32x"], "sega32x", "the mark its console looks for")));
    }
    if let Some(h) = neo_geo_pocket(head) {
        return Ok(Some(h));
    }
    if let Some(h) = mega_drive(head).or_else(|| game_boy(head)).or_else(|| advance(head)).or_else(|| ds(head)) {
        return Ok(Some(h));
    }
    match sega_8_bit(src)? {
        Some(h) => Ok(Some(h)),
        None => snes(src),
    }
}

/// A PBP: an older system's disc packaged for the newer, or the newer's own.
fn package<R: Read + Seek>(src: &mut Source<R>, head: &[u8]) -> io::Result<Header> {
    let data = le::<4>(head, 0x24).unwrap_or_default();
    let holds = src.at(data, 8)?;
    let older = holds.starts_with(b"PSISOIMG") || holds.starts_with(b"PSTITLE");
    let (platform, why) = if older { ("ps1", "a package holding a disc") } else { ("psp", "a package's header") };
    Ok(Header::of(&["pbp"], platform, why))
}

/// One licence for two models; a byte says it's for colour.
fn neo_geo_pocket(head: &[u8]) -> Option<Header> {
    let by = [&b" LICENSED BY SNK CORPORATION"[..], b"COPYRIGHT BY SNK CORPORATION"];
    by.iter().any(|b| head.starts_with(b)).then(|| match head.get(0x23) {
        Some(0x10) => Header::of(&["ngc"], "ngpc", "a cartridge's header, for colour"),
        _ => Header::of(&["ngp"], "ngp", "a cartridge's header"),
    })
}

fn mega_drive(head: &[u8]) -> Option<Header> {
    let system = head.get(0x100..0x110)?;
    let named = [&b"SEGA MEGA DRIVE"[..], b"SEGA GENESIS", b" SEGA MEGA DRIVE", b" SEGA GENESIS", b"SEGA_MEGA_DRIVE"];
    if named.iter().any(|n| system.starts_with(n)) {
        return Some(Header::of(&["md", "gen", "bin"], "megadrive", "the system its header names"));
    }
    let copied = head[1] == 3 && head[8..11] == [0xAA, 0xBB, 6];
    copied.then(|| Header::of(&["smd"], "megadrive", "a copier's header"))
}

/// The start of the picture every cartridge shows, and the header's own
/// checksum.
fn game_boy(head: &[u8]) -> Option<Header> {
    let shown = head.get(0x104..0x10C)? == [0xCE, 0xED, 0x66, 0x66, 0xCC, 0x0D, 0x00, 0x0B];
    let sum = head.get(0x134..0x14D)?.iter().fold(0u8, |x, b| x.wrapping_sub(*b).wrapping_sub(1));
    if !shown || *head.get(0x14D)? != sum {
        return None;
    }
    let colour = head[0x143] & 0x80 != 0;
    Some(match colour {
        true => Header::of(&["gbc"], "gbc", "a cartridge's header, for colour"),
        false => Header::of(&["gb"], "gb", "a cartridge's header"),
    })
}

fn advance(head: &[u8]) -> Option<Header> {
    let sum = head.get(0xA0..0xBD)?.iter().fold(0u8, |x, b| x.wrapping_sub(*b)).wrapping_sub(0x19);
    let is = head[3] == 0xEA && head[0xB2] == 0x96 && *head.get(0xBD)? == sum;
    is.then(|| Header::of(&["gba"], "gba", "a cartridge's header"))
}

fn ds(head: &[u8]) -> Option<Header> {
    let sum = head.get(..0x15E)?.iter().fold(0xFFFFu16, |crc, b| {
        (0..8).fold(crc ^ u16::from(*b), |c, _| if c & 1 == 1 { (c >> 1) ^ 0xA001 } else { c >> 1 })
    });
    let is = le::<2>(head, 0x15C) == Some(0xCF56) && le::<2>(head, 0x15E) == Some(u64::from(sum));
    is.then(|| Header::of(&["nds"], "nds", "a cartridge's header"))
}

/// Two systems' cartridges have one header; its region says which.
fn sega_8_bit<R: Read + Seek>(src: &mut Source<R>) -> io::Result<Option<Header>> {
    for at in [0x7FF0, 0x3FF0, 0x1FF0] {
        let header = src.at(at, 16)?;
        if header.len() == 16 && header.starts_with(b"TMR SEGA") {
            return Ok(Some(match header[15] >> 4 {
                5..=7 => Header::of(&["gg"], "gamegear", "a cartridge's header, for a handheld"),
                _ => Header::of(&["sms"], "mastersystem", "a cartridge's header"),
            }));
        }
    }
    Ok(None)
}

/// No magic: a title, a map mode, and a checksum beside its complement, at
/// one of the places a cartridge has them, after a copier's header if it
/// has one.
fn snes<R: Read + Seek>(src: &mut Source<R>) -> io::Result<Option<Header>> {
    let copier = if src.len % 0x8000 == 0x200 { 0x200 } else { 0 };
    for at in [0x7FC0, 0xFFC0, 0x40_FFC0] {
        let header = src.at(copier + at, 0x20)?;
        let (Some(complement), Some(sum)) = (le::<2>(&header, 0x1C), le::<2>(&header, 0x1E)) else { continue };
        let titled = header[..21].iter().all(|b| matches!(b, 0x20..=0x7E | 0xA0..=0xDF));
        let named = header[..21].iter().any(|b| *b != b' ');
        if titled && named && header[0x15] & 0xE0 == 0x20 && complement ^ sum == 0xFFFF {
            let why = "a cartridge's title and checksum";
            return Ok(Some(Header { confidence: READ, ..Header::of(&["sfc", "smc"], "snes", why) }));
        }
    }
    Ok(None)
}

/// A console's disc, or a container of one, by its own magic.
pub fn console_disc(head: &[u8], formats: &'static [&'static str]) -> Option<Header> {
    if be::<4>(head, 0x1C) == Some(0xC233_9F3D) {
        return Some(Header::of(formats, "gamecube", "a disc's header"));
    }
    (be::<4>(head, 0x18) == Some(0x5D1C_9EA3)).then(|| Header::of(formats, "wii", "a disc's header"))
}

/// What says a container's `kind` of disc: 0-based among the two.
pub fn of_two(kind: Option<u64>, formats: &'static [&'static str]) -> Header {
    let why = "the disc its header says it holds";
    match kind {
        Some(0) => Header::of(formats, "gamecube", why),
        Some(1) => Header::of(formats, "wii", why),
        _ => Header::format(formats, For::Unsaid, "a disc container's header"),
    }
}
