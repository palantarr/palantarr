//! An MPEG transport stream (a broadcast's `.ts`, a Blu-ray's `.m2ts`):
//! its streams as its program map lists them, each video's picture size
//! from its sequence header ([`crate::es`]), and how long it runs from its
//! first and last timestamps. Its first [`TS_HEAD`] and last [`TS_TAIL`]
//! bytes are read: never the whole file.

use std::io::{self, Read, Seek};

use crate::bytes::be16;
use crate::{Kind, Probe, Stream, read_at};

/// A transport stream packet's size; a Blu-ray's carries a 4-byte
/// timestamp before each.
pub(crate) const PACKET: usize = 188;
const M2TS_PACKET: usize = 192;
const SYNC: u8 = 0x47;

/// How much of its start is read: the program map, and each video's
/// first sequence header.
const TS_HEAD: u64 = 4 * 1024 * 1024;
/// How much of its end is read, for its last timestamps.
const TS_TAIL: u64 = 1024 * 1024;
/// The most of a video's stream kept, to find its sequence header in.
pub(crate) const ES_MAX: usize = 1024 * 1024;
/// Timestamps' clock, and where they wrap.
const CLOCK: f64 = 90_000.0;
const WRAP: u64 = 1 << 33;

/// The packet size of a stream starting `head`; none when it's no
/// transport stream: a sync byte where each of its first packets starts,
/// two at least.
pub(crate) fn packet_size(head: &[u8]) -> Option<usize> {
    [PACKET, M2TS_PACKET].into_iter().find(|&size| {
        let starts: Vec<usize> = (0..3).map(|n| size - PACKET + n * size).take_while(|&at| at < head.len()).collect();
        starts.len() >= 2 && starts.iter().all(|&at| head[at] == SYNC)
    })
}

/// `r` (`len` bytes long), a transport stream of `size`-byte packets.
pub(crate) fn ts<R: Read + Seek>(r: &mut R, len: u64, size: usize) -> io::Result<Probe> {
    let head = read_at(r, 0, TS_HEAD, len)?;
    let Some(map) = program_map(&head, size) else { return Ok(Probe::default()) };
    let mut streams: Vec<Stream> = map.iter().map(|(_, s)| s.clone()).collect();
    for ((pid, _), s) in map.iter().zip(&mut streams) {
        if s.kind == Kind::Video
            && let Some(codec) = s.codec.as_deref()
        {
            let mut es = Vec::new();
            for p in packets(&head, size).filter(|p| p.pid == *pid).skip_while(|p| !p.start) {
                es.extend_from_slice(p.payload);
                if es.len() >= ES_MAX {
                    break;
                }
            }
            (s.width, s.height) = crate::es::picture_size(codec, &es).unzip();
        }
    }
    let pids: Vec<u16> = map.iter().map(|(pid, _)| *pid).collect();
    let first = timestamps(&head, size, &pids).min();
    // From a packet's start: the file's are where its first is.
    let from = len.saturating_sub(TS_TAIL) / size as u64 * size as u64;
    let last = timestamps(&read_at(r, from, TS_TAIL, len)?, size, &pids).max();
    Ok(Probe { duration_secs: span(first, last), streams, ..Probe::default() })
}

/// A packet's stream (its PID), whether a unit starts in it, and its
/// payload.
struct Packet<'a> {
    pid: u16,
    start: bool,
    payload: &'a [u8],
}

/// Each whole packet in `buf` (from a packet's start), but those out of
/// sync or carrying no payload.
fn packets(buf: &[u8], size: usize) -> impl Iterator<Item = Packet<'_>> {
    buf.chunks_exact(size).filter_map(move |c| {
        let p = &c[size - PACKET..];
        if p[0] != SYNC {
            return None;
        }
        let at = match (p[3] >> 4) & 3 {
            1 => 4,
            3 => 5 + usize::from(p[4]),
            _ => return None,
        };
        Some(Packet {
            pid: u16::from(p[1] & 0x1F) << 8 | u16::from(p[2]),
            start: p[1] & 0x40 != 0,
            payload: p.get(at..)?,
        })
    })
}

/// The table section starting in `payload` (a unit's first), as far as
/// this packet holds it.
fn section(payload: &[u8]) -> Option<&[u8]> {
    let s = payload.get(1 + usize::from(*payload.first()?)..)?;
    let len = usize::from(be16(s, 1)? & 0x0FFF);
    // Its CRC (the last 4 bytes) left off.
    s.get(..(3 + len).checked_sub(4)?)
}

/// Its first program's streams, each by its PID, in the program map's
/// order: the program association table (PID 0) names the map's PID.
fn program_map(head: &[u8], size: usize) -> Option<Vec<(u16, Stream)>> {
    let pat = packets(head, size).filter(|p| p.pid == 0 && p.start).find_map(|p| section(p.payload))?;
    let map_pid =
        pat.get(8..)?.as_chunks::<4>().0.iter().find(|e| be16(&e[..], 0) != Some(0)).and_then(|e| be16(&e[..], 2))?
            & 0x1FFF;
    let pmt = packets(head, size)
        .filter(|p| p.pid == map_pid && p.start)
        .find_map(|p| section(p.payload).filter(|s| s.first() == Some(&2)))?;
    let mut at = 12 + usize::from(be16(pmt, 10)? & 0x0FFF);
    let mut out = Vec::new();
    while let (Some(&kind), Some(pid), Some(info)) = (pmt.get(at), be16(pmt, at + 1), be16(pmt, at + 3)) {
        let descriptors = pmt.get(at + 5..at + 5 + usize::from(info & 0x0FFF)).unwrap_or_default();
        out.push((pid & 0x1FFF, stream(kind, descriptors)));
        at += 5 + usize::from(info & 0x0FFF);
    }
    Some(out)
}

/// A stream's kind and codec (ffmpeg's name for it).
type Known = (Kind, &'static str);

/// The stream types whose type alone names their codec.
const STREAM_TYPES: [(u8, Known); 21] = [
    (0x01, (Kind::Video, "mpeg1video")),
    (0x02, (Kind::Video, "mpeg2video")),
    (0x10, (Kind::Video, "mpeg4")),
    (0x1B, (Kind::Video, "h264")),
    (0x24, (Kind::Video, "hevc")),
    (0xEA, (Kind::Video, "vc1")),
    (0x03, (Kind::Audio, "mp2")),
    (0x04, (Kind::Audio, "mp2")),
    (0x0F, (Kind::Audio, "aac")),
    (0x11, (Kind::Audio, "aac_latm")),
    (0x81, (Kind::Audio, "ac3")),
    (0x82, (Kind::Audio, "dts")),
    (0x85, (Kind::Audio, "dts")),
    (0x86, (Kind::Audio, "dts")),
    (0xA2, (Kind::Audio, "dts")),
    (0x83, (Kind::Audio, "truehd")),
    (0x84, (Kind::Audio, "eac3")),
    (0x87, (Kind::Audio, "eac3")),
    (0xA1, (Kind::Audio, "eac3")),
    (0x90, (Kind::Subtitle, "hdmv_pgs_subtitle")),
    (0x92, (Kind::Subtitle, "hdmv_text_subtitle")),
];

/// A private stream known by a descriptor of its tag, or by its
/// registered format.
type Marks = (Option<u8>, Option<&'static [u8; 4]>);

/// A private stream's (type 0x06) codec, by the first of its marks it
/// carries.
const PRIVATE: [(Marks, Known); 6] = [
    ((Some(0x6A), Some(b"AC-3")), (Kind::Audio, "ac3")),
    ((Some(0x7A), Some(b"EAC3")), (Kind::Audio, "eac3")),
    ((Some(0x7B), None), (Kind::Audio, "dts")),
    ((None, Some(b"Opus")), (Kind::Audio, "opus")),
    ((Some(0x59), None), (Kind::Subtitle, "dvb_subtitle")),
    ((Some(0x56), None), (Kind::Subtitle, "dvb_teletext")),
];

/// A stream of `stream_type` described by `descriptors`: its codec
/// (ffmpeg's name for it, else its type) and language.
fn stream(stream_type: u8, descriptors: &[u8]) -> Stream {
    let tags = tagged(descriptors);
    let (kind, codec) = match codec(stream_type, &tags) {
        Some((kind, codec)) => (kind, codec.to_owned()),
        None => (Kind::Other, format!("0x{stream_type:02x}")),
    };
    Stream { codec: Some(codec), language: language(&tags), ..Stream::of(kind) }
}

/// Each descriptor in `descriptors`: its tag and body.
fn tagged(descriptors: &[u8]) -> Vec<(u8, &[u8])> {
    let mut tags = Vec::new();
    let mut at = 0;
    while let (Some(&tag), Some(&len)) = (descriptors.get(at), descriptors.get(at + 1)) {
        tags.push((tag, descriptors.get(at + 2..at + 2 + usize::from(len)).unwrap_or_default()));
        at += 2 + usize::from(len);
    }
    tags
}

/// A stream's kind and codec, by its `stream_type` and, a private one's,
/// its descriptors' `tags`.
fn codec(stream_type: u8, tags: &[(u8, &[u8])]) -> Option<Known> {
    if let Some(&(_, known)) = STREAM_TYPES.iter().find(|(t, _)| *t == stream_type) {
        return Some(known);
    }
    let registered = tags.iter().find(|(t, _)| *t == 0x05).and_then(|(_, b)| b.get(..4));
    let fits = |tag: Option<u8>, format: Option<&[u8; 4]>| {
        tag.is_some_and(|tag| tags.iter().any(|(t, _)| *t == tag))
            || format.is_some_and(|f| registered == Some(f.as_slice()))
    };
    PRIVATE
        .iter()
        .filter(|_| stream_type == 0x06)
        .find(|((tag, format), _)| fits(*tag, *format))
        .map(|&(_, known)| known)
}

/// Its language: ISO 639's descriptor, or a DVB subtitle's or teletext's
/// own.
fn language(tags: &[(u8, &[u8])]) -> Option<String> {
    tags.iter()
        .find(|(t, _)| matches!(t, 0x0A | 0x59 | 0x56))
        .and_then(|(_, b)| b.get(..3))
        .map(|l| String::from_utf8_lossy(l).to_ascii_lowercase())
        .filter(|l| l.chars().all(|c| c.is_ascii_lowercase()) && l != "und")
}

/// The presentation timestamps of the units of `pids` starting in `buf`.
fn timestamps<'a>(buf: &'a [u8], size: usize, pids: &'a [u16]) -> impl Iterator<Item = u64> + 'a {
    packets(buf, size).filter(|p| p.start && pids.contains(&p.pid)).filter_map(|p| {
        let pes = p.payload;
        if pes.get(..3) != Some(&[0, 0, 1]) || pes.get(7)? & 0x80 == 0 {
            return None;
        }
        pts(pes.get(9..)?)
    })
}

/// The timestamp coded in `b`'s first five bytes (a PES header's PTS).
pub(crate) fn pts(b: &[u8]) -> Option<u64> {
    let b = b.get(..5)?;
    Some(
        u64::from(b[0] >> 1 & 0x07) << 30
            | u64::from(b[1]) << 22
            | u64::from(b[2] >> 1) << 15
            | u64::from(b[3]) << 7
            | u64::from(b[4] >> 1),
    )
}

/// How long a stream runs from its `first` timestamp to its `last`, in
/// seconds, the clock wrapping once between them.
pub(crate) fn span(first: Option<u64>, last: Option<u64>) -> Option<f64> {
    first.zip(last).map(|(first, last)| {
        let ticks = if last >= first { last - first } else { last + WRAP - first };
        ticks as f64 / CLOCK
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codec_of(stream_type: u8, descriptors: &[u8]) -> (Kind, String, Option<String>) {
        let s = stream(stream_type, descriptors);
        (s.kind, s.codec.unwrap_or_default(), s.language)
    }

    #[test]
    fn a_stream_type_names_its_codec() {
        for (t, (kind, codec)) in STREAM_TYPES {
            assert_eq!(codec_of(t, &[]), (kind, codec.to_owned(), None));
        }
        assert_eq!(codec_of(0x42, &[]), (Kind::Other, "0x42".to_owned(), None));
    }

    #[test]
    fn a_private_stream_is_named_by_its_descriptors() {
        let named = |descriptors: &[u8]| codec_of(0x06, descriptors).1;
        assert_eq!(named(&[0x6A, 0]), "ac3");
        assert_eq!(named(&[0x05, 4, b'A', b'C', b'-', b'3']), "ac3");
        assert_eq!(named(&[0x05, 4, b'E', b'A', b'C', b'3']), "eac3");
        assert_eq!(named(&[0x7A, 0]), "eac3");
        assert_eq!(named(&[0x7B, 0]), "dts");
        assert_eq!(named(&[0x05, 4, b'O', b'p', b'u', b's']), "opus");
        assert_eq!(named(&[0x59, 0]), "dvb_subtitle");
        assert_eq!(named(&[0x56, 0]), "dvb_teletext");
        assert_eq!(codec_of(0x06, &[0x05, 4, b'A', b'B', b'C', b'D']), (Kind::Other, "0x06".to_owned(), None));
        assert_eq!(codec_of(0x1B, &[0x6A, 0]).1, "h264", "a descriptor names a private stream only");
    }

    #[test]
    fn a_language_is_its_descriptors_unless_undetermined() {
        let language = |descriptors: &[u8]| codec_of(0x0F, descriptors).2;
        assert_eq!(language(&[0x0A, 4, b'E', b'N', b'G', 0]).as_deref(), Some("eng"));
        assert_eq!(language(&[0x59, 8, b'd', b'e', b'u', 0x10, 0, 1, 0, 1]).as_deref(), Some("deu"));
        assert_eq!(language(&[0x0A, 4, b'u', b'n', b'd', 0]), None);
        assert_eq!(language(&[0x0A, 4, b'1', b'2', b'3', 0]), None);
        assert_eq!(language(&[0x0A, 2, b'e', b'n']), None);
    }
}
