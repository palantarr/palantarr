//! An MPEG program stream (a `.mpg`, a DVD's `.vob`): its streams as its
//! packets carry them, each video's picture size from its sequence header
//! ([`crate::es`]), and how long it runs from its first and last
//! timestamps. Its first [`PS_HEAD`] and last [`PS_TAIL`] bytes are read:
//! never the whole file.

use std::io::{self, Read, Seek};

use crate::bytes::be16;
use crate::ts::{ES_MAX, pts, span};
use crate::{Kind, Probe, Stream, read_at};

/// How much of its start is read: each stream's first packets.
const PS_HEAD: u64 = 1024 * 1024;
/// How much of its end is read, for its last timestamps.
const PS_TAIL: u64 = 1024 * 1024;
/// The start codes it's made of: a pack's header, the stream's end, and
/// the private stream a DVD carries its other audio and subtitles in.
const PACK: u8 = 0xBA;
const END: u8 = 0xB9;
const PRIVATE: u8 = 0xBD;

/// A stream by its id, a private one's by its substream's too.
type Key = (u8, Option<u8>);

/// `r` (`len` bytes long), a program stream.
pub(crate) fn ps<R: Read + Seek>(r: &mut R, len: u64) -> io::Result<Probe> {
    let head = read_at(r, 0, PS_HEAD, len)?;
    // Each stream in the order they first come, and as much of it as a
    // header is found in.
    let mut seen: Vec<(Key, Vec<u8>)> = Vec::new();
    for p in Packets::of(&head) {
        let key = (p.id, (p.id == PRIVATE).then(|| p.payload.first().copied()).flatten());
        let at = seen.iter().position(|(k, _)| *k == key).unwrap_or_else(|| {
            seen.push((key, Vec::new()));
            seen.len() - 1
        });
        let es = &mut seen[at].1;
        if es.len() < ES_MAX {
            es.extend_from_slice(p.payload);
        }
    }
    let streams = seen.iter().filter_map(|(key, es)| stream(*key, es)).collect();
    let first = Packets::of(&head).filter_map(|p| p.pts).min();
    let last = Packets::of(&read_at(r, len.saturating_sub(PS_TAIL), PS_TAIL, len)?).filter_map(|p| p.pts).max();
    Ok(Probe { duration_secs: span(first, last), streams, ..Probe::default() })
}

/// The stream of `id` (and a private one's `substream`) whose packets'
/// payloads are `es`: none for one carrying nothing to watch or hear.
fn stream((id, substream): Key, es: &[u8]) -> Option<Stream> {
    let (kind, codec) = match (id, substream) {
        (0xE0..=0xEF, _) => (Kind::Video, video_codec(es)),
        (0xC0..=0xDF, _) => (Kind::Audio, audio_codec(es)),
        (PRIVATE, Some(0x80..=0x87)) => (Kind::Audio, Some("ac3")),
        (PRIVATE, Some(0x88..=0x8F)) => (Kind::Audio, Some("dts")),
        (PRIVATE, Some(0xA0..=0xA7)) => (Kind::Audio, Some("pcm_dvd")),
        (PRIVATE, Some(0x20..=0x3F)) => (Kind::Subtitle, Some("dvd_subtitle")),
        _ => return None,
    };
    let mut s = Stream { codec: codec.map(str::to_owned), ..Stream::of(kind) };
    if let Some(codec) = codec.filter(|_| kind == Kind::Video) {
        (s.width, s.height) = crate::es::picture_size(codec, es).unzip();
    }
    Some(s)
}

/// MPEG-1's or MPEG-2's video, by its sequence header: MPEG-2's has its
/// extension after it.
fn video_codec(es: &[u8]) -> Option<&'static str> {
    if !es.windows(4).any(|w| w == [0, 0, 1, 0xB3]) {
        return None;
    }
    let extended = es.windows(5).any(|w| w[..4] == [0, 0, 1, 0xB5] && w[4] >> 4 == 1);
    Some(if extended { "mpeg2video" } else { "mpeg1video" })
}

/// MPEG audio's layer, by its first frame's header.
fn audio_codec(es: &[u8]) -> Option<&'static str> {
    let header = es.windows(2).find(|w| w[0] == 0xFF && w[1] & 0xE0 == 0xE0)?;
    match header[1] >> 1 & 3 {
        3 => Some("mp1"),
        2 => Some("mp2"),
        1 => Some("mp3"),
        _ => None,
    }
}

/// A packet of a stream: its id, its timestamp, and its payload.
struct Packet<'a> {
    id: u8,
    pts: Option<u64>,
    payload: &'a [u8],
}

/// Each whole packet in `buf`, walked from its first pack's header, and
/// from the next where what's there is no packet.
struct Packets<'a> {
    buf: &'a [u8],
    at: Option<usize>,
}

impl<'a> Packets<'a> {
    fn of(buf: &'a [u8]) -> Self {
        Packets { buf, at: pack_from(buf, 0) }
    }
}

impl<'a> Iterator for Packets<'a> {
    type Item = Packet<'a>;

    fn next(&mut self) -> Option<Packet<'a>> {
        loop {
            let at = self.at?;
            let b = &self.buf[at..];
            let size = match (b.get(..3), b.get(3).copied()) {
                (Some([0, 0, 1]), Some(PACK)) => pack_size(b),
                (Some([0, 0, 1]), Some(END)) => Some(4),
                (Some([0, 0, 1]), Some(0xBB..)) => be16(b, 4).map(|n| 6 + usize::from(n)),
                _ => None,
            };
            let Some(size) = size else {
                self.at = pack_from(self.buf, at + 1);
                continue;
            };
            // A packet the buffer ends in isn't one.
            let packet = b.get(..size)?;
            self.at = Some(at + size);
            if let Some(p) = pes(packet) {
                return Some(p);
            }
        }
    }
}

/// Where the first pack's header at or after `from` is.
fn pack_from(buf: &[u8], from: usize) -> Option<usize> {
    buf.get(from..)?.windows(4).position(|w| w == [0, 0, 1, PACK]).map(|n| from + n)
}

/// A pack header's size: MPEG-2's (its stuffing after it) or MPEG-1's.
fn pack_size(b: &[u8]) -> Option<usize> {
    match b.get(4)? >> 4 {
        0b0100..=0b0111 => Some(14 + usize::from(b.get(13)? & 7)),
        0b0010 => Some(12),
        _ => None,
    }
}

/// `p` as a packet of a stream of audio, video or the private one: its
/// header MPEG-2's or MPEG-1's.
fn pes(p: &[u8]) -> Option<Packet<'_>> {
    let id = p[3];
    if !matches!(id, 0xC0..=0xEF | PRIVATE) {
        return None;
    }
    let body = p.get(6..)?;
    let (pts, from) = if body.first()? >> 6 == 2 {
        let timed = body.get(1)? & 0x80 != 0;
        (timed.then(|| pts(body.get(3..)?)).flatten(), 3 + usize::from(*body.get(2)?))
    } else {
        // Stuffing, then its buffer's size, then its timestamps.
        let mut at = body.iter().position(|&b| b != 0xFF)?;
        if body[at] >> 6 == 1 {
            at += 2;
        }
        match body.get(at)? >> 4 {
            2 => (pts(body.get(at..)?), at + 5),
            3 => (pts(body.get(at..)?), at + 10),
            _ => (None, at + 1),
        }
    };
    Some(Packet { id, pts, payload: body.get(from..)? })
}
