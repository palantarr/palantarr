//! An AVI's streams and running time from its header list (`hdrl`): the
//! main header's frame count and rate (an OpenDML file's whole count where
//! it has one), each stream's kind and format, a video's picture size. Its
//! first [`AVI_HEAD`] bytes are read: the header list comes before the
//! media.

use std::io::{self, Read, Seek};

use crate::bytes::{le16, le32};
use crate::{Kind, Probe, Stream, read_at, text};

/// How much of an AVI is read.
const AVI_HEAD: u64 = 1024 * 1024;

/// `r` (`len` bytes long), an AVI.
pub(crate) fn avi<R: Read + Seek>(r: &mut R, len: u64) -> io::Result<Probe> {
    let head = read_at(r, 0, AVI_HEAD, len)?;
    let Some(hdrl) = head.get(12..).and_then(|top| list(top, b"hdrl")) else { return Ok(Probe::default()) };
    let main = chunk(hdrl, b"avih");
    let per_frame = main.and_then(|m| le32(m, 0));
    // Past a gigabyte the main header counts the first part's frames only.
    let whole = list(hdrl, b"odml").and_then(|o| chunk(o, b"dmlh")).and_then(|d| le32(d, 0));
    let frames = whole.or_else(|| main.and_then(|m| le32(m, 16)));
    let duration_secs =
        per_frame.zip(frames).filter(|(p, f)| *p > 0 && *f > 0).map(|(p, f)| f64::from(p) * f64::from(f) / 1e6);
    let streams =
        chunks(hdrl).filter(|(id, b)| id == b"LIST" && b.get(..4) == Some(b"strl")).map(|(_, b)| stream(&b[4..]));
    Ok(Probe { duration_secs, streams: streams.collect(), ..Probe::default() })
}

/// A stream list (`strl`): its kind by its header (`strh`), its codec by
/// its format (`strf`): a video's compression and size, an audio's format
/// tag.
fn stream(strl: &[u8]) -> Stream {
    let format = chunk(strl, b"strf").unwrap_or_default();
    match chunk(strl, b"strh").and_then(|h| h.get(..4)) {
        Some(b"vids") => {
            let size = |at| le32(format, at).map(|v| (v as i32).unsigned_abs()).filter(|v| *v > 0);
            let codec = format.get(16..20).map(text).map(|c| c.trim().to_owned()).filter(|c| !c.is_empty());
            Stream { codec, width: size(4), height: size(8), ..Stream::of(Kind::Video) }
        }
        Some(b"auds") => Stream { codec: le16(format, 0).map(audio_format), ..Stream::of(Kind::Audio) },
        Some(b"txts") => Stream::of(Kind::Subtitle),
        _ => Stream::of(Kind::Other),
    }
}

/// Common audio format tags, by ffmpeg's name for each.
const AUDIO_FORMATS: [(u16, &str); 12] = [
    (0x0001, "pcm"),
    (0x0050, "mp2"),
    (0x0055, "mp3"),
    (0x00FF, "aac"),
    (0x1610, "aac"),
    (0x0161, "wmav2"),
    (0x0162, "wmapro"),
    (0x2000, "ac3"),
    (0x2001, "dts"),
    (0x674F, "vorbis"),
    (0x6750, "vorbis"),
    (0x6751, "vorbis"),
];

/// An audio format tag, by ffmpeg's name for it where it's a common one.
fn audio_format(tag: u16) -> String {
    AUDIO_FORMATS.iter().find(|(t, _)| *t == tag).map_or_else(|| format!("0x{tag:04x}"), |(_, name)| (*name).to_owned())
}

/// Each chunk directly in `buf`: its id and body (cut to what was read).
fn chunks(buf: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    let mut at = 0usize;
    std::iter::from_fn(move || {
        let id: [u8; 4] = buf.get(at..at + 4)?.try_into().ok()?;
        let size = le32(buf, at + 4)? as usize;
        let start = at + 8;
        let end = start.saturating_add(size).min(buf.len());
        // Bodies are padded to an even length.
        at = start.saturating_add(size).saturating_add(size & 1);
        Some((id, &buf[start..end]))
    })
}

fn chunk<'a>(buf: &'a [u8], id: &[u8; 4]) -> Option<&'a [u8]> {
    chunks(buf).find(|(i, _)| i == id).map(|(_, b)| b)
}

/// The list of `kind` directly in `buf`: its children.
fn list<'a>(buf: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    chunks(buf).find(|(id, b)| id == b"LIST" && b.get(..4) == Some(kind)).map(|(_, b)| &b[4..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_audio_format_is_its_name_or_its_tag() {
        for (tag, name) in AUDIO_FORMATS {
            assert_eq!(audio_format(tag), name);
        }
        assert_eq!(audio_format(0x0011), "0x0011");
    }
}
