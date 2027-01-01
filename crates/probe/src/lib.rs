//! What a media file holds, from its headers: its duration, streams, own
//! title and tags, for Matroska (`.mkv`, `.webm`), MP4 (`.mp4`, `.m4v`,
//! `.mov`, `.m4a`, `.m4b`), AVI, MPEG transport streams (`.ts`, `.m2ts`),
//! MPEG program streams (`.mpg`, `.vob`) and audio (MP3, FLAC, Ogg and what
//! else `lofty` reads); an archive's entries and comic metadata
//! ([`archive`]), and a comic's cover ([`cover`]); whether a disc's video
//! can be read ([`disc`]); whether it can be whole ([`broken`]); and its
//! OpenSubtitles-style hash. Only headers are read (a Matroska file's or an
//! AVI's first MiB, an MP4's boxes by their sizes, a transport or program
//! stream's first and last MiBs, an audio file's tags and first and last
//! frames, an archive's directory), and the hash reads 128 KiB: never the
//! whole file. What isn't read says so, and what it is where its first bytes
//! say ([`Probed::Unread`]).

mod archive;
mod audio;
mod avi;
mod broken;
mod bytes;
pub mod disc;
mod es;
mod inside;
mod kinds;
mod ps;
mod rar;
mod sevenz;
#[cfg(feature = "testing")]
pub mod testing;
mod ts;
mod udf;

use std::io::{self, BufReader, Read, Seek, SeekFrom};

use bytes::{be16, be32, be64};

pub use archive::{
    Archive, ComicInfo, ENTRY_MAX, Entry, archive, archive_reader, cover, cover_reader, is_page, pages, read_entry,
    read_entry_reader,
};
pub use broken::{BROKEN_HEAD, Broken, broken, broken_head, broken_reader};
pub use inside::{Inside, Mark};
pub use kinds::{HEAD, kinds};

/// What a stream carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Video,
    Audio,
    Subtitle,
    Other,
}

/// One stream in a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stream {
    pub kind: Kind,
    /// As the container names it: `V_MPEGH/ISO/HEVC`, `avc1`, an AVI's
    /// `XVID`; a transport stream's by ffmpeg's name for its type (`h264`).
    pub codec: Option<String>,
    /// As the container names it (ISO 639-2, `eng`), or its default where
    /// it has one (Matroska's, `eng`); none when unsaid or undetermined.
    pub language: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

impl Stream {
    /// A stream of `kind`, nothing else known of it.
    pub(crate) fn of(kind: Kind) -> Self {
        Stream { kind, codec: None, language: None, width: None, height: None }
    }
}

/// What a file's headers say.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Probe {
    pub duration_secs: Option<f64>,
    /// The title the file gives itself (Matroska's, an MP4's `©nam`, an
    /// audio file's tag), if any.
    pub title: Option<String>,
    /// What else its tags say (an MP4's or an audio file's).
    pub tags: Tags,
    pub streams: Vec<Stream>,
}

/// What [`probe`] made of a file.
#[derive(Clone, Debug, PartialEq)]
pub enum Probed {
    /// A container this reads, and what its headers say.
    Read(Probe),
    /// One this doesn't: what its first bytes say it is ([`kinds`]'
    /// likeliest extension: `wmv`, `zip`), none when they say nothing this
    /// knows.
    Unread(Option<&'static str>),
}

impl Probed {
    /// What its headers say; none when it wasn't read.
    pub fn read(self) -> Option<Probe> {
        match self {
            Probed::Read(p) => Some(p),
            Probed::Unread(_) => None,
        }
    }
}

/// What a file's tags say beyond its title: ID3, Vorbis comments, APE or
/// an MP4's atoms. Each none when unsaid.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tags {
    pub artist: Option<String>,
    pub album_artist: Option<String>,
    pub album: Option<String>,
    /// Its track's number on its disc.
    pub track: Option<u32>,
    pub disc: Option<u32>,
    pub year: Option<i32>,
}

/// The file at `path`, probed.
pub fn probe(path: &std::path::Path) -> io::Result<Probed> {
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    probe_reader(&mut f, len)
}

/// `r` (`len` bytes long), probed. Read through a buffer: `lofty` reads a
/// byte a call where it looks for a frame.
pub fn probe_reader<R: Read + Seek>(r: &mut R, len: u64) -> io::Result<Probed> {
    let r = &mut BufReader::new(r);
    let head = read_at(r, 0, HEAD as u64, len)?;
    let at = |from: usize, magic: &[u8]| head.get(from..from + magic.len()) == Some(magic);
    let read = if at(0, &[0x1A, 0x45, 0xDF, 0xA3]) {
        Some(matroska(&read_at(r, 0, MKV_HEAD, len)?))
    } else if head.len() >= 8 && MP4_TOP.contains(&&head[4..8]) {
        Some(mp4(r, len)?)
    } else if at(0, b"RIFF") && at(8, b"AVI ") {
        Some(avi::avi(r, len)?)
    } else if let Some(size) = ts::packet_size(&head) {
        Some(ts::ts(r, len, size)?)
    } else if at(0, &[0, 0, 1, 0xBA]) {
        // Not its audio's frames, which `lofty` would read it as.
        Some(ps::ps(r, len)?)
    } else if archive::format(&head).is_some() {
        // An archive ([`archive`]) isn't: a page in it may start like an
        // MPEG frame, and `lofty` would read it as one, through to its end.
        None
    } else {
        audio::audio(r, len)?
    };
    Ok(read.map_or_else(|| Probed::Unread(kinds(&head).first().copied()), Probed::Read))
}

/// The [`hash`] of the file at `path`.
pub fn hash_file(path: &std::path::Path) -> io::Result<u64> {
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    hash(&mut f, len)
}

/// The hash OpenSubtitles keys files by: the file's size plus its first and
/// last 64 KiB as little-endian 64-bit words, wrapping.
pub fn hash<R: Read + Seek>(r: &mut R, len: u64) -> io::Result<u64> {
    const CHUNK: u64 = 64 * 1024;
    let mut sum = len;
    for start in [0, len.saturating_sub(CHUNK)] {
        let mut buf = vec![0u8; len.min(CHUNK) as usize];
        r.seek(SeekFrom::Start(start))?;
        let got = read_up_to(r, &mut buf)?;
        for word in buf[..got].as_chunks::<8>().0 {
            sum = sum.wrapping_add(u64::from_le_bytes(*word));
        }
    }
    Ok(sum)
}

/// Up to `n` bytes of `r` (`len` long) from `at`.
fn read_at<R: Read + Seek>(r: &mut R, at: u64, n: u64, len: u64) -> io::Result<Vec<u8>> {
    let mut buf = vec![0u8; n.min(len.saturating_sub(at)) as usize];
    r.seek(SeekFrom::Start(at))?;
    let got = read_up_to(r, &mut buf)?;
    buf.truncate(got);
    Ok(buf)
}

fn read_up_to<R: Read>(r: &mut R, buf: &mut [u8]) -> io::Result<usize> {
    let mut got = 0;
    while got < buf.len() {
        match r.read(&mut buf[got..])? {
            0 => break,
            n => got += n,
        }
    }
    Ok(got)
}

// ── Matroska ────────────────────────────────────────────────────────────────

/// How much of a Matroska file is read: its headers come before its media.
const MKV_HEAD: u64 = 1024 * 1024;

const SEGMENT: u32 = 0x1853_8067;
const INFO: u32 = 0x1549_A966;
const TRACKS: u32 = 0x1654_AE6B;
const CLUSTER: u32 = 0x1F43_B675;
const TIMESTAMP_SCALE: u32 = 0x2A_D7B1;
const DURATION: u32 = 0x4489;
const TITLE: u32 = 0x7BA9;
const TRACK_ENTRY: u32 = 0xAE;
const TRACK_TYPE: u32 = 0x83;
const CODEC_ID: u32 = 0x86;
const LANGUAGE: u32 = 0x22_B59C;
const VIDEO: u32 = 0xE0;
const PIXEL_WIDTH: u32 = 0xB0;
const PIXEL_HEIGHT: u32 = 0xBA;
/// A track's language when it names none: Matroska's default.
const DEFAULT_LANGUAGE: &str = "eng";

/// An element in `buf` at `at`: its id, its body's range (cut to what was
/// read), and whether all of it was.
fn element(buf: &[u8], at: usize) -> Option<(u32, std::ops::Range<usize>, bool)> {
    let first = *buf.get(at)?;
    let id_len = first.leading_zeros() as usize + 1;
    if id_len > 4 || at + id_len > buf.len() {
        return None;
    }
    let id = buf[at..at + id_len].iter().fold(0u32, |a, b| (a << 8) | u32::from(*b));
    let (size, size_len) = vint(buf, at + id_len)?;
    let start = at + id_len + size_len;
    let end = size.map_or(buf.len(), |s| start.saturating_add(usize::try_from(s).unwrap_or(usize::MAX)));
    Some((id, start..end.min(buf.len()), end <= buf.len()))
}

/// A size: its value (none, unknown) and its length.
fn vint(buf: &[u8], at: usize) -> Option<(Option<u64>, usize)> {
    let first = *buf.get(at)?;
    let len = first.leading_zeros() as usize + 1;
    if len > 8 || at + len > buf.len() {
        return None;
    }
    let marker_cleared = u64::from(first) & ((1u64 << (8 - len)) - 1);
    let value = buf[at + 1..at + len].iter().fold(marker_cleared, |a, b| (a << 8) | u64::from(*b));
    let all_ones = (1u64 << (7 * len)) - 1;
    Some(((value != all_ones).then_some(value), len))
}

/// Each element directly in `body`, while they parse.
fn children(buf: &[u8], body: std::ops::Range<usize>) -> Vec<(u32, std::ops::Range<usize>, bool)> {
    let mut out = Vec::new();
    let mut at = body.start;
    while at < body.end {
        let Some(e) = element(&buf[..body.end], at) else { break };
        at = e.1.end;
        let whole = e.2;
        out.push(e);
        if !whole {
            break;
        }
    }
    out
}

fn uint(b: &[u8]) -> u64 {
    b.iter().take(8).fold(0u64, |a, x| (a << 8) | u64::from(*x))
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).trim_end_matches('\0').to_owned()
}

fn matroska(buf: &[u8]) -> Probe {
    let mut p = Probe::default();
    let top = children(buf, 0..buf.len());
    let Some((_, segment, _)) = top.into_iter().find(|e| e.0 == SEGMENT) else { return p };
    for (id, body, whole) in children(buf, segment) {
        if id == CLUSTER || !whole {
            break;
        }
        match id {
            INFO => {
                let (mut scale, mut duration) = (1_000_000u64, None);
                for (id, b, _) in children(buf, body) {
                    match id {
                        TIMESTAMP_SCALE => scale = uint(&buf[b]),
                        TITLE => p.title = Some(text(&buf[b])).filter(|t| !t.trim().is_empty()),
                        DURATION if b.len() == 8 => {
                            duration = Some(f64::from_be_bytes(buf[b].try_into().ok().unwrap_or_default()))
                        }
                        DURATION if b.len() == 4 => {
                            duration = Some(f64::from(f32::from_be_bytes(buf[b].try_into().ok().unwrap_or_default())));
                        }
                        _ => {}
                    }
                }
                p.duration_secs = duration.map(|d| d * scale as f64 / 1e9);
            }
            TRACKS => {
                for (id, entry, _) in children(buf, body) {
                    if id == TRACK_ENTRY {
                        p.streams.push(track(buf, entry));
                    }
                }
            }
            _ => {}
        }
    }
    p
}

fn track(buf: &[u8], entry: std::ops::Range<usize>) -> Stream {
    let mut s = Stream { language: Some(DEFAULT_LANGUAGE.into()), ..Stream::of(Kind::Other) };
    for (id, b, _) in children(buf, entry) {
        match id {
            TRACK_TYPE => {
                s.kind = match uint(&buf[b]) {
                    1 => Kind::Video,
                    2 => Kind::Audio,
                    17 => Kind::Subtitle,
                    _ => Kind::Other,
                }
            }
            CODEC_ID => s.codec = Some(text(&buf[b])),
            LANGUAGE => s.language = Some(text(&buf[b])).filter(|l| !l.is_empty() && l != "und"),
            VIDEO => {
                for (id, b, _) in children(buf, b) {
                    match id {
                        PIXEL_WIDTH => s.width = u32::try_from(uint(&buf[b])).ok(),
                        PIXEL_HEIGHT => s.height = u32::try_from(uint(&buf[b])).ok(),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    s
}

// ── MP4 ─────────────────────────────────────────────────────────────────────

/// Boxes an MP4 may start with.
const MP4_TOP: [&[u8]; 6] = [b"ftyp", b"moov", b"mdat", b"free", b"skip", b"wide"];

/// The most of a `moov` read: its tables grow with the media's length.
const MOOV_MAX: u64 = 32 * 1024 * 1024;

/// The box at `at` in `r` (`len` bytes long): its type, its size (to the
/// file's end, for one that says none) and its header's; none where there's
/// no box.
fn box_at<R: Read + Seek>(r: &mut R, at: u64, len: u64) -> io::Result<Option<([u8; 4], u64, u64)>> {
    let head = read_at(r, at, 16, len)?;
    let (Some(small), Some(kind)) = (be32(&head, 0), head.get(4..8)) else { return Ok(None) };
    let (size, header) = match (small, be64(&head, 8)) {
        (1, Some(large)) => (large, 16),
        (0, _) => (len - at, 8),
        (small, _) => (u64::from(small), 8),
    };
    Ok((size >= header).then(|| ([kind[0], kind[1], kind[2], kind[3]], size, header)))
}

fn mp4<R: Read + Seek>(r: &mut R, len: u64) -> io::Result<Probe> {
    let mut at = 0u64;
    while len.checked_sub(at).is_some_and(|left| left >= 8) {
        let Some((kind, size, header)) = box_at(r, at, len)? else { break };
        if &kind == b"moov" {
            let body_len = (size - header).min(MOOV_MAX).min(len.saturating_sub(at + header));
            let mut moov = vec![0u8; body_len as usize];
            r.seek(SeekFrom::Start(at + header))?;
            let got = read_up_to(r, &mut moov)?;
            moov.truncate(got);
            return Ok(movie(&moov));
        }
        let Some(next) = at.checked_add(size) else { break };
        at = next;
    }
    Ok(Probe::default())
}

/// Each box directly in `buf`: its type and body.
fn boxes(buf: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut out = Vec::new();
    let mut at = 0usize;
    while at + 8 <= buf.len() {
        let size = u32::from_be_bytes(buf[at..at + 4].try_into().expect("4 bytes")) as usize;
        let kind: [u8; 4] = buf[at + 4..at + 8].try_into().expect("4 bytes");
        let (header, size) = match size {
            1 if at + 16 <= buf.len() => (
                16,
                usize::try_from(u64::from_be_bytes(buf[at + 8..at + 16].try_into().expect("8 bytes")))
                    .unwrap_or(usize::MAX),
            ),
            0 => (8, buf.len() - at),
            s => (8, s),
        };
        if size < header || size > buf.len() - at {
            break;
        }
        out.push((kind, &buf[at + header..at + size]));
        at += size;
    }
    out
}

fn child<'a>(buf: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(buf).into_iter().find(|b| &b.0 == kind).map(|b| b.1)
}

fn movie(moov: &[u8]) -> Probe {
    let mut p = Probe::default();
    if let Some(mvhd) = child(moov, b"mvhd") {
        let (scale, duration) = if mvhd.first() == Some(&1) {
            (be32(mvhd, 20), be64(mvhd, 24))
        } else {
            (be32(mvhd, 12), be32(mvhd, 16).map(u64::from))
        };
        if let (Some(scale), Some(duration)) = (scale.filter(|s| *s > 0), duration) {
            p.duration_secs = Some(duration as f64 / f64::from(scale));
        }
    }
    for (kind, trak) in boxes(moov) {
        if &kind == b"trak" {
            p.streams.push(mp4_track(trak));
        }
    }
    if let Some(ilst) = child(moov, b"udta").and_then(mp4_ilst) {
        let value = |kind: &[u8; 4]| child(ilst, kind).and_then(|b| child(b, b"data")).and_then(|d| d.get(8..));
        let text = |kind: &[u8; 4]| value(kind).map(text).filter(|t| !t.trim().is_empty());
        // `trkn` and `disk`: two zero bytes, the number, then the total.
        let number = |kind: &[u8; 4]| value(kind).and_then(|v| be16(v, 2)).map(u32::from).filter(|n| *n > 0);
        p.title = text(b"\xa9nam");
        p.tags = Tags {
            artist: text(b"\xa9ART"),
            album_artist: text(b"aART"),
            album: text(b"\xa9alb"),
            track: number(b"trkn"),
            disc: number(b"disk"),
            year: text(b"\xa9day").and_then(|d| d.get(..4)?.parse().ok()),
        };
    }
    p
}

/// An MP4's tags: its `udta`'s `meta`/`ilst`, each `data` in a box named
/// for what it says (`©nam`, `©ART`, `trkn`).
fn mp4_ilst(udta: &[u8]) -> Option<&[u8]> {
    let meta = child(udta, b"meta")?;
    // A full box: its version and flags before its children.
    let meta = if meta.get(..4) == Some(&[0; 4]) { &meta[4..] } else { meta };
    child(meta, b"ilst")
}

fn mp4_track(trak: &[u8]) -> Stream {
    let mut s = Stream::of(Kind::Other);
    if let Some(tkhd) = child(trak, b"tkhd") {
        let at = if tkhd.first() == Some(&1) { 88 } else { 76 };
        s.width = be16(tkhd, at).map(u32::from).filter(|w| *w > 0);
        s.height = be16(tkhd, at + 4).map(u32::from).filter(|h| *h > 0);
    }
    let Some(mdia) = child(trak, b"mdia") else { return s };
    if let Some(mdhd) = child(mdia, b"mdhd") {
        let at = if mdhd.first() == Some(&1) { 32 } else { 20 };
        s.language = be16(mdhd, at).and_then(|packed| {
            let l: String =
                [10, 5, 0].iter().map(|shift| char::from(((packed >> shift) & 0x1F) as u8 + 0x60)).collect();
            (l.chars().all(|c| c.is_ascii_lowercase()) && l != "und").then_some(l)
        });
    }
    if let Some(hdlr) = child(mdia, b"hdlr") {
        s.kind = match hdlr.get(8..12) {
            Some(b"vide") => Kind::Video,
            Some(b"soun") => Kind::Audio,
            Some(b"sbtl" | b"text" | b"subt") => Kind::Subtitle,
            _ => Kind::Other,
        };
    }
    let stsd = child(mdia, b"minf").and_then(|m| child(m, b"stbl")).and_then(|s| child(s, b"stsd"));
    s.codec = stsd.and_then(|b| b.get(12..16)).map(|c| String::from_utf8_lossy(c).trim().to_owned());
    s
}
