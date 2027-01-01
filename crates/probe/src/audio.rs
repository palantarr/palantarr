//! An audio file's own tags, by `lofty`: ID3 (MP3), Vorbis comments (FLAC,
//! Ogg), APE and the rest it reads, MP4 aside (read with the video); cover
//! art isn't read. Its running time is read here, not by `lofty`, whose
//! reckoning panics on damaged files: FLAC's stream info, an Ogg stream's
//! last granule, an MP3's Xing or VBRI frame count or, failing those, its
//! first frame's bitrate against its size. Tags, the audio's first 64 KiB
//! and the file's last are read: never the whole file, and never more than
//! [`TAGS_MAX`] looking for them.

use std::io::{self, BufReader, Read, Seek, SeekFrom};

use crate::bytes::{be32, le16, le32, le64};
use lofty::config::{ParseOptions, ParsingMode};
use lofty::file::FileType;
use lofty::prelude::{Accessor, ItemKey, TaggedFileExt};
use lofty::tag::Tag;

use crate::{Kind, Probe, Stream, Tags, read_at};

/// `r` (`len` bytes long) as an audio file; none if it's none `lofty` knows
/// by its start.
pub(crate) fn audio<R: Read + Seek>(r: &mut R, len: u64) -> io::Result<Option<Probe>> {
    r.seek(SeekFrom::Start(0))?;
    let options = ParseOptions::new().read_cover_art(false).read_properties(false).parsing_mode(ParsingMode::Relaxed);
    let within = BufReader::new(Within { inner: &mut *r, left: TAGS_MAX });
    let Ok(guessed) = lofty::probe::Probe::new(within).options(options).guess_file_type() else { return Ok(None) };
    let Some(kind) = guessed.file_type().filter(|t| *t != FileType::Mp4) else { return Ok(None) };
    if matches!(kind, FileType::Mpeg | FileType::Aac) && !framed(guessed.into_inner().into_inner().inner, len)? {
        return Ok(None);
    }
    r.seek(SeekFrom::Start(0))?;
    let within = BufReader::new(Within { inner: &mut *r, left: TAGS_MAX });
    let guessed = lofty::probe::Probe::with_file_type(within, kind).options(options);
    let stream = Stream { codec: Some(format!("{kind:?}").to_lowercase()), ..Stream::of(Kind::Audio) };
    let mut p = Probe { streams: vec![stream], ..Probe::default() };
    // Known by its start though its tags don't read: still an audio file.
    if let Ok(file) = guessed.read() {
        // Its main tag first, then any other (an MP3's ID3v1) for what that leaves.
        let tags: Vec<&Tag> = file.primary_tag().into_iter().chain(file.tags()).collect();
        let first =
            |f: &dyn Fn(&Tag) -> Option<String>| tags.iter().find_map(|t| f(t)).filter(|s| !s.trim().is_empty());
        p.title = first(&|t| t.title().map(|s| s.into_owned()));
        p.tags = Tags {
            artist: first(&|t| t.artist().map(|s| s.into_owned())),
            album_artist: first(&|t| t.get_string(ItemKey::AlbumArtist).map(str::to_owned)),
            album: first(&|t| t.album().map(|s| s.into_owned())),
            track: tags.iter().find_map(|t| t.track()).filter(|n| *n > 0),
            disc: tags.iter().find_map(|t| t.disk()).filter(|n| *n > 0),
            year: tags.iter().find_map(|t| t.date()).map(|d| i32::from(d.year)).filter(|y| *y > 0),
        };
    }
    p.duration_secs = match kind {
        FileType::Flac => flac(&audio_start(r, len)?.1),
        FileType::Opus | FileType::Vorbis | FileType::Speex => ogg(&audio_start(r, len)?.1, &tail(r, len)?),
        FileType::Mpeg => {
            let (start, b) = audio_start(r, len)?;
            mpeg(&b, len.saturating_sub(start))
        }
        _ => None,
    }
    .filter(|s| s.is_finite() && *s > 0.0);
    Ok(Some(p))
}

/// The most read of a file for its tags: more than a tag with its cover art
/// is long. `lofty` looks for an MP3's next frame to the file's end, over
/// and over in a file that only seems to be one.
const TAGS_MAX: u64 = 64 * 1024 * 1024;

/// `inner`, which stops being read once `left` bytes have been.
struct Within<R> {
    inner: R,
    left: u64,
}

impl<R: Read> Read for Within<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.left == 0 {
            return Err(io::Error::other("no tags within what's read for them"));
        }
        let got = self.inner.read(buf)?;
        self.left = self.left.saturating_sub(got as u64);
        Ok(got)
    }
}

impl<R: Seek> Seek for Within<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.inner.seek(to)
    }
}

/// How far into a file its first frame may start: about where `lofty` stops
/// looking for one.
const START_MAX: usize = 36 + 1024;

/// Whether `r`, which has what looks like an audio frame's header near its
/// start, is audio: it has a tag before it, or another frame right after it.
/// Four bytes of anything encrypted or compressed often look like one.
fn framed<R: Read + Seek>(r: &mut R, len: u64) -> io::Result<bool> {
    let b = read_at(r, 0, END, len)?;
    if b.starts_with(b"ID3") {
        return Ok(true);
    }
    // Its version, layer and sample rate, the same in each of a file's.
    let sound = |b: &[u8]| (b[1] & 0xFE, b[2] & 0x0C);
    // Three in a row, or as many as there are to the file's end.
    let in_a_row = |start: usize| {
        let mut at = start;
        for n in 0..3 {
            if n > 0 && at as u64 >= len {
                return true;
            }
            let Some(here) = b.get(at..) else { return false };
            let Some(size) = frame(here).map(|f| f.size).or_else(|| adts(here)) else { return false };
            if sound(here) != sound(&b[start..]) {
                return false;
            }
            at += size;
        }
        true
    };
    Ok((0..b.len().min(START_MAX)).any(in_a_row))
}

/// The length of the AAC frame whose ADTS header `b` starts with, if one
/// does.
fn adts(b: &[u8]) -> Option<usize> {
    let h = b.get(..6)?;
    let known = h[0] == 0xFF && h[1] & 0xF6 == 0xF0 && (h[2] >> 2) & 0x0F < 13;
    let size = (usize::from(h[3] & 3) << 11) | (usize::from(h[4]) << 3) | usize::from(h[5] >> 5);
    (known && size > 7).then_some(size)
}

/// How much of either end is read for the running time.
const END: u64 = 64 * 1024;

/// Where the audio starts, past an ID3v2 tag if it has one (often holding
/// cover art), and its first 64 KiB.
fn audio_start<R: Read + Seek>(r: &mut R, len: u64) -> io::Result<(u64, Vec<u8>)> {
    let id3 = read_at(r, 0, 10, len)?;
    let start = if id3.len() == 10 && id3.starts_with(b"ID3") {
        let size = id3[6..10].iter().fold(0u64, |a, x| (a << 7) | u64::from(x & 0x7F));
        10 + size + if id3[5] & 0x10 != 0 { 10 } else { 0 }
    } else {
        0
    };
    Ok((start, read_at(r, start, END, len)?))
}

fn tail<R: Read + Seek>(r: &mut R, len: u64) -> io::Result<Vec<u8>> {
    read_at(r, len.saturating_sub(END), END, len)
}

/// A FLAC's samples over its rate, from its stream info (its first block).
fn flac(b: &[u8]) -> Option<f64> {
    if b.get(..4)? != b"fLaC" || b.get(4)? & 0x7F != 0 {
        return None;
    }
    let info = b.get(8..8 + 34)?;
    let rate = (u32::from(info[10]) << 12) | (u32::from(info[11]) << 4) | (u32::from(info[12]) >> 4);
    let samples = (u64::from(info[13] & 0x0F) << 32) | u64::from(be32(info, 14)?);
    (rate > 0 && samples > 0).then(|| samples as f64 / f64::from(rate))
}

/// An Ogg stream's last granule over its rate (Opus's 48 kHz, less its
/// pre-skip; Vorbis's and Speex's from their first packet).
fn ogg(head: &[u8], tail: &[u8]) -> Option<f64> {
    if head.get(..4)? != b"OggS" {
        return None;
    }
    let serial = le32(head, 14)?;
    let packet = &head.get(27 + usize::from(*head.get(26)?)..)?;
    let (rate, skip) = if packet.starts_with(b"OpusHead") {
        (48_000, u64::from(le16(packet, 10)?))
    } else if packet.starts_with(b"\x01vorbis") {
        (le32(packet, 12)?, 0)
    } else if packet.starts_with(b"Speex   ") {
        (le32(packet, 36)?, 0)
    } else {
        return None;
    };
    // The last page of this stream that ends a packet.
    let granule = (0..tail.len().saturating_sub(27))
        .rev()
        .filter(|at| &tail[*at..*at + 4] == b"OggS" && le32(tail, at + 14) == Some(serial))
        .find_map(|at| le64(tail, at + 6).filter(|g| *g != u64::MAX))?;
    (rate > 0).then(|| granule.saturating_sub(skip) as f64 / f64::from(rate))
}

/// An MP3's running time, `b` its audio's start and `len` its audio's
/// length: its Xing (or Info) or VBRI frame count, or its first frame's
/// bitrate against its length.
fn mpeg(b: &[u8], len: u64) -> Option<f64> {
    let at = (0..b.len().saturating_sub(4)).find(|at| frame(&b[*at..]).is_some())?;
    let f = frame(&b[at..])?;
    let frames = [f.side + 4, 36].into_iter().find_map(|off| {
        let tag = b.get(at + off..at + off + 4)?;
        match tag {
            b"Xing" | b"Info" if be32(b, at + off + 4)? & 1 != 0 => be32(b, at + off + 8),
            b"VBRI" => be32(b, at + off + 14),
            _ => None,
        }
    });
    match frames {
        Some(n) if n > 0 => Some(f64::from(n) * f64::from(f.samples) / f64::from(f.rate)),
        _ => Some(len.saturating_sub(at as u64) as f64 * 8.0 / f64::from(f.bitrate)),
    }
}

/// What an MPEG audio frame's header says.
struct Frame {
    rate: u32,
    /// Bits a second.
    bitrate: u32,
    samples: u32,
    /// Its length in bytes, its header's too.
    size: usize,
    /// Its side information's length, after the header.
    side: usize,
}

const BITRATES: [[u32; 14]; 5] = [
    [32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448],
    [32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384],
    [32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320],
    [32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256],
    [8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
];

/// The MPEG audio frame header at `b`'s start, if one is.
fn frame(b: &[u8]) -> Option<Frame> {
    let h = b.get(..4)?;
    if h[0] != 0xFF || h[1] & 0xE0 != 0xE0 {
        return None;
    }
    let (version, layer) = ((h[1] >> 3) & 3, (h[1] >> 1) & 3);
    let (bitrate, rate, mono) = (usize::from(h[2] >> 4), usize::from((h[2] >> 2) & 3), h[3] >> 6 == 3);
    if version == 1 || layer == 0 || bitrate == 0 || bitrate == 15 || rate == 3 {
        return None;
    }
    let mpeg1 = version == 3;
    let table = match (mpeg1, layer) {
        (true, 3) => 0,
        (true, 2) => 1,
        (true, _) => 2,
        (false, 3) => 3,
        (false, _) => 4,
    };
    // MPEG-2 halves MPEG-1's rates, MPEG-2.5 quarters them.
    let rate = [44_100, 48_000, 32_000][rate] >> (3 - version.max(1));
    let samples = match layer {
        3 => 384,
        2 => 1152,
        _ if mpeg1 => 1152,
        _ => 576,
    };
    let side = match (mpeg1, mono) {
        (true, true) => 17,
        (true, false) => 32,
        (false, true) => 9,
        (false, false) => 17,
    };
    let bits = BITRATES[table][bitrate - 1] * 1000;
    let padding = u32::from((h[2] >> 1) & 1);
    // Layer I counts in fours.
    let size = if layer == 3 { (12 * bits / rate + padding) * 4 } else { samples / 8 * bits / rate + padding };
    Some(Frame { rate, bitrate: bits, samples, size: size as usize, side })
}
