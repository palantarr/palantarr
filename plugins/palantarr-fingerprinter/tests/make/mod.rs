//! The corpus's files, made: nothing here is anyone's game. A disc is an
//! ISO 9660 image of a few made-up text files, a ROM its header and zeros.

use std::collections::BTreeMap;

use palantarr_probe::testing::{In, mkv, mkv_track, mp4_titled, rar5, zip};
use serde::Deserialize;

const SECTOR: usize = 2048;

/// How to make a file.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Make {
    /// How long it is, zeros where nothing else is written.
    pub len: usize,
    /// What's written over them: where, and what (`hex:0a0b`, or as it is).
    pub at: Vec<(usize, String)>,
    /// The checksums filled in, that a header carries of itself.
    pub sum: Option<Sum>,
    pub disc: Option<Disc>,
    /// An archive of these, by name.
    pub zip: Vec<(String, Make)>,
    pub rar: Vec<(String, Make)>,
    /// One of the probe's own.
    pub media: Option<Media>,
    /// Fills it with bytes that are no header's, first.
    pub noise: bool,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sum {
    Gb,
    Gba,
    Nds,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Media {
    Mkv,
    Mp4,
}

/// A disc image: its boot sector's text, its volume's system, its files.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Disc {
    pub boot: String,
    /// None: no file system at all.
    pub system: Option<String>,
    pub files: BTreeMap<String, String>,
    #[serde(rename = "as")]
    pub kept: Kept,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kept {
    #[default]
    Iso,
    /// Raw sectors, of mode 1 or mode 2.
    Raw1,
    Raw2,
    Cso,
}

fn text(of: &str) -> Vec<u8> {
    match of.strip_prefix("hex:") {
        Some(hex) => (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect(),
        None => of.as_bytes().to_vec(),
    }
}

impl Make {
    pub fn bytes(&self) -> Vec<u8> {
        let archived = |of: &[(String, Make)], pack: fn(&[In]) -> Vec<u8>| {
            let made: Vec<(&str, Vec<u8>)> = of.iter().map(|(name, m)| (name.as_str(), m.bytes())).collect();
            pack(&made.iter().map(|(name, bytes)| In(name, bytes, false)).collect::<Vec<_>>())
        };
        let mut out = match (&self.disc, self.media) {
            (Some(d), _) => d.bytes(),
            (_, Some(Media::Mkv)) => mkv(1000.0, &[mkv_track(1, "V_VP9", None, Some((64, 36)))], false),
            (_, Some(Media::Mp4)) => mp4_titled("A Made-up Film"),
            _ if !self.zip.is_empty() => archived(&self.zip, zip),
            _ if !self.rar.is_empty() => archived(&self.rar, rar5),
            _ if self.noise => (0..self.len as u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8 | 1).collect(),
            _ => vec![],
        };
        out.resize(out.len().max(self.len), 0);
        for (at, what) in &self.at {
            let what = text(what);
            out[*at..*at + what.len()].copy_from_slice(&what);
        }
        match self.sum {
            Some(Sum::Gb) => {
                out[0x14D] = out[0x134..0x14D].iter().fold(0, |x: u8, b| x.wrapping_sub(*b).wrapping_sub(1))
            }
            Some(Sum::Gba) => {
                out[0xBD] = out[0xA0..0xBD].iter().fold(0, |x: u8, b| x.wrapping_sub(*b)).wrapping_sub(0x19)
            }
            Some(Sum::Nds) => {
                let sum = crc16(&out[..0x15E]).to_le_bytes();
                out[0x15E..0x160].copy_from_slice(&sum);
            }
            None => {}
        }
        out
    }
}

fn crc16(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0xFFFF, |crc, b| {
        (0..8).fold(crc ^ u16::from(*b), |c, _| if c & 1 == 1 { (c >> 1) ^ 0xA001 } else { c >> 1 })
    })
}

impl Disc {
    pub fn bytes(&self) -> Vec<u8> {
        let iso = self.iso();
        match self.kept {
            Kept::Iso => iso,
            Kept::Raw1 => raw(&iso, 1),
            Kept::Raw2 => raw(&iso, 2),
            Kept::Cso => cso(&iso),
        }
    }

    fn iso(&self) -> Vec<u8> {
        let mut out = vec![0; SECTOR * 24];
        out[..self.boot.len()].copy_from_slice(self.boot.as_bytes());
        let Some(system) = &self.system else { return out };
        let mut root = [entry(b"\0", 18, SECTOR, true), entry(b"\x01", 18, SECTOR, true)].concat();
        for (n, (name, holds)) in self.files.iter().enumerate() {
            let (dir, at) = (name.ends_with('/'), 19 + n);
            root.extend(entry(name.trim_end_matches('/').as_bytes(), at, holds.len(), dir));
            out[at * SECTOR..at * SECTOR + holds.len()].copy_from_slice(holds.as_bytes());
        }
        out[18 * SECTOR..18 * SECTOR + root.len()].copy_from_slice(&root);
        let volume = &mut out[16 * SECTOR..17 * SECTOR];
        volume[..7].copy_from_slice(b"\x01CD001\x01");
        volume[8..72].fill(b' ');
        volume[8..8 + system.len()].copy_from_slice(system.as_bytes());
        volume[40..47].copy_from_slice(b"MADE_UP");
        volume[156..190].copy_from_slice(&entry(b"\0", 18, SECTOR, true));
        out
    }
}

/// A directory's record of a file.
fn entry(name: &[u8], at: usize, size: usize, dir: bool) -> Vec<u8> {
    let len = (33 + name.len()).next_multiple_of(2);
    let mut e = vec![0; len];
    e[0] = len as u8;
    for (from, n) in [(2, at), (10, size)] {
        e[from..from + 4].copy_from_slice(&(n as u32).to_le_bytes());
        e[from + 4..from + 8].copy_from_slice(&(n as u32).to_be_bytes());
    }
    e[25] = if dir { 2 } else { 0 };
    e[32] = name.len() as u8;
    e[33..33 + name.len()].copy_from_slice(name);
    e
}

/// `iso` in raw 2352-byte sectors, without their error correction.
pub fn raw(iso: &[u8], mode: u8) -> Vec<u8> {
    let sector = |(n, data): (usize, &[u8])| {
        let mut s = vec![0; 2352];
        s[1..11].fill(0xFF);
        s[14] = (n % 75) as u8;
        s[15] = mode;
        let from = if mode == 2 { 24 } else { 16 };
        s[from..from + data.len()].copy_from_slice(data);
        s
    };
    iso.chunks(SECTOR).enumerate().flat_map(sector).collect()
}

fn cso(iso: &[u8]) -> Vec<u8> {
    let blocks: Vec<Vec<u8>> = iso.chunks(SECTOR).map(|b| miniz_oxide::deflate::compress_to_vec(b, 6)).collect();
    let mut out = b"CISO".to_vec();
    out.extend(0x18u32.to_le_bytes());
    out.extend((iso.len() as u64).to_le_bytes());
    out.extend((SECTOR as u32).to_le_bytes());
    out.extend([1, 0, 0, 0]);
    let mut at = 0x18 + 4 * (blocks.len() + 1);
    for b in &blocks {
        out.extend((at as u32).to_le_bytes());
        at += b.len();
    }
    out.extend((at as u32).to_le_bytes());
    out.extend(blocks.concat());
    out
}
