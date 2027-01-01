//! Whether a Blu-ray's or DVD's video can be read, by the streams
//! themselves, in its folder or its image: what lies beside them (the
//! folders a copy protection leaves) says nothing. It's only looked at, and
//! nothing here undoes an encryption.

use std::{
    fs::File,
    io::{self, Read, Seek},
    path::Path,
};

use crate::{
    read_at,
    udf::{BLOCK, Entry, Image},
};

/// A Blu-ray's stream is packets of 192 bytes, each with a sync byte after
/// the 4 of its time, and is encrypted 32 packets at a time but for the
/// first 16 bytes: only the first packet's sync byte is then in its place.
const PACKET: usize = 192;
const SYNC_AT: usize = 4;
const SYNC: u8 = 0x47;
const UNIT: usize = 32 * PACKET;
/// How many of its first units are looked at.
const UNITS: usize = 8;

/// A DVD's is blocks, some of them scrambled, and its first ones may not be:
/// how many are looked at in a row, and in how many places.
const BLOCKS: u64 = 16;
const PLACES: u64 = 16;

/// How many of a disc's streams are named.
const NAMED: usize = 3;

/// Why a stream can't be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    Encrypted,
    /// What's where most of its video should be isn't any.
    Broken,
}

/// A disc's streams: how many, and those that can't be read, by file name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Disc {
    pub streams: usize,
    /// How long the longest is, in bytes, and the longest that can be read.
    longest: u64,
    readable: u64,
    pub faults: Vec<(String, Fault)>,
}

impl Disc {
    /// Whether a title of it can be read: a stream at least half as long as
    /// its longest. A menu alone, which may be when its film isn't, is none.
    pub fn playable(&self) -> bool {
        self.readable > 0 && self.readable >= self.longest / 2
    }

    /// What of it can't be read, and why, in words: none when all can.
    pub fn unreadable(&self) -> Option<String> {
        let words = [(Fault::Encrypted, "encrypted"), (Fault::Broken, "damaged or cut short")];
        let said = words.iter().filter_map(|(fault, words)| {
            let names: Vec<&str> = self.faults.iter().filter(|(_, f)| f == fault).map(|(n, _)| n.as_str()).collect();
            match names.len() {
                0 => None,
                n if n == self.streams => Some(format!("its video is {words}")),
                1 => Some(format!("{} is {words}", names[0])),
                n if n > NAMED => Some(format!("{} and {} more are {words}", names[..NAMED].join(", "), n - NAMED)),
                n => Some(format!("{} and {} are {words}", names[..n - 1].join(", "), names[n - 1])),
            }
        });
        Some(said.collect::<Vec<_>>().join("; ")).filter(|s| !s.is_empty())
    }
}

/// What looking at a stream found.
type Found = Result<(), Fault>;

/// A kind of disc.
struct Kind {
    /// Its folder, and the one in it with its streams.
    folder: &'static str,
    streams: Option<&'static str>,
    /// Whether a file there is one, by its name.
    is_stream: fn(&str) -> bool,
    /// What `len` bytes, read as asked, are: none when there's nothing to say.
    look: fn(u64, &mut Reading) -> io::Result<Option<Found>>,
}

/// Reads bytes of a stream: where from, and how many.
type Reading<'a> = dyn FnMut(u64, u64) -> io::Result<Vec<u8>> + 'a;

static KINDS: [Kind; 2] = [
    Kind { folder: "BDMV", streams: Some("STREAM"), is_stream: |n| has_ext(n, "m2ts"), look: bluray },
    Kind { folder: "VIDEO_TS", streams: None, is_stream: |n| has_ext(n, "vob"), look: dvd },
];

fn has_ext(name: &str, ext: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, e)| e.eq_ignore_ascii_case(ext))
}

fn bluray(_: u64, read: &mut Reading) -> io::Result<Option<Found>> {
    let bytes = read(0, (UNITS * UNIT) as u64)?;
    let synced = |p: &&[u8]| p[SYNC_AT] == SYNC;
    let (mut packets, mut in_place) = (0, 0);
    for unit in bytes.chunks(UNIT) {
        let whole: Vec<&[u8]> = unit.as_chunks::<PACKET>().0.iter().map(|p| &p[..]).collect();
        // Holes aren't: nothing was ever written there.
        let noise = whole.iter().filter(|p| !synced(p) && p.iter().any(|b| *b != 0)).count();
        if whole.first().is_some_and(synced) && noise * 2 > whole.len() {
            return Ok(Some(Err(Fault::Encrypted)));
        }
        packets += whole.len();
        in_place += whole.iter().filter(|p| synced(p)).count();
    }
    // A few bad ones a player gets past.
    Ok(Some(if in_place * 2 > packets { Ok(()) } else { Err(Fault::Broken) }))
}

fn dvd(len: u64, read: &mut Reading) -> io::Result<Option<Found>> {
    if len == 0 {
        // A menu there's none of.
        return Ok(None);
    }
    let blocks = len / BLOCK;
    let mut packs = 0;
    for place in 0..PLACES {
        let bytes = read(blocks * place / PLACES * BLOCK, BLOCKS * BLOCK)?;
        for block in bytes.as_chunks::<{ BLOCK as usize }>().0.iter().filter(|b| b.starts_with(&[0, 0, 1, 0xBA])) {
            packs += 1;
            // Its packet's own mark, of one that holds video or sound.
            if matches!(block[17], 0xBD | 0xC0..=0xEF) && block[20] & 0x30 != 0 {
                return Ok(Some(Err(Fault::Encrypted)));
            }
        }
    }
    Ok(Some(if packs == 0 { Err(Fault::Broken) } else { Ok(()) }))
}

/// Adds what a stream, `name`, `len` bytes long, was found to be.
fn add(disc: &mut Disc, name: &str, len: u64, found: Option<Found>) {
    let Some(found) = found else { return };
    disc.streams += 1;
    disc.longest = disc.longest.max(len);
    match found {
        Ok(()) => disc.readable = disc.readable.max(len),
        Err(fault) => disc.faults.push((name.to_owned(), fault)),
    }
}

/// The disc at `path`: an image, a disc's own folder (`BDMV`, `VIDEO_TS`),
/// or the folder that's in. None when it's neither, or has no stream.
pub fn disc(path: &Path) -> io::Result<Option<Disc>> {
    if !path.is_dir() {
        let mut file = File::open(path)?;
        let len = file.metadata()?.len();
        return reader(&mut file, len);
    }
    let named = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mut folders = entries(path)?;
    folders.push((named, path.to_owned()));
    let is = |k: &'static Kind| Some((k, folders.iter().find(|(n, _)| k.folder.eq_ignore_ascii_case(n))?.1.as_path()));
    let Some((kind, path)) = KINDS.iter().find_map(is) else { return Ok(None) };
    let within = match kind.streams {
        Some(name) => entries(path)?.into_iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, at)| at),
        None => Some(path.to_owned()),
    };
    let mut streams = within.map_or(Ok(vec![]), |at| entries(&at))?;
    streams.retain(|(name, _)| (kind.is_stream)(name));
    streams.sort();
    let mut disc = Disc::default();
    for (name, at) in streams {
        let mut file = File::open(at)?;
        let len = file.metadata()?.len();
        add(&mut disc, &name, len, (kind.look)(len, &mut |at, n| read_at(&mut file, at, n, len))?);
    }
    Ok(Some(disc).filter(|d| d.streams > 0))
}

fn entries(folder: &Path) -> io::Result<Vec<(String, std::path::PathBuf)>> {
    let named = |e: io::Result<std::fs::DirEntry>| e.map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()));
    std::fs::read_dir(folder)?.map(named).collect()
}

/// The disc whose image `r` is, `len` bytes long. None when it's no image
/// of one.
pub fn reader<R: Read + Seek>(r: &mut R, len: u64) -> io::Result<Option<Disc>> {
    let Some((mut image, root)) = Image::open(r, len)? else { return Ok(None) };
    for kind in &KINDS {
        let mut folder = image.find(&root, kind.folder)?;
        if let (Some(whole), Some(within)) = (&folder, kind.streams) {
            folder = image.find(whole, within)?;
        }
        let Some(folder) = folder else { continue };
        let mut streams: Vec<Entry> = image.files(&folder, kind.is_stream)?;
        streams.sort_by(|a, b| a.name.cmp(&b.name));
        let mut disc = Disc::default();
        for s in &streams {
            add(&mut disc, &s.name, s.len, (kind.look)(s.len, &mut |at, n| image.read(s, at, n))?);
        }
        if disc.streams > 0 {
            return Ok(Some(disc));
        }
    }
    Ok(None)
}
