//! What a file's headers say, from files built here byte by byte.

use std::io::Cursor;

use palantarr_probe::testing::{mkv, mkv_track as track};
use palantarr_probe::{Kind, Probed, archive_reader, hash, probe_reader};

#[test]
fn a_matroska_files_duration_and_streams() {
    let bytes = mkv(
        1_320_500.0,
        &[
            track(1, "V_MPEGH/ISO/HEVC", None, Some((1920, 1080))),
            track(2, "A_EAC3", Some("eng"), None),
            track(2, "A_AAC", Some("ger"), None),
            track(17, "S_TEXT/UTF8", Some("eng"), None),
        ],
        false,
    );
    let len = bytes.len() as u64;
    let p = probe_reader(&mut Cursor::new(bytes), len).unwrap().read().expect("a matroska file");
    assert_eq!(p.duration_secs.map(f64::round), Some(1321.0));
    let kinds: Vec<_> = p.streams.iter().map(|s| s.kind).collect();
    assert_eq!(kinds, [Kind::Video, Kind::Audio, Kind::Audio, Kind::Subtitle]);
    assert_eq!((p.streams[0].width, p.streams[0].height), (Some(1920), Some(1080)));
    assert_eq!(p.streams[0].codec.as_deref(), Some("V_MPEGH/ISO/HEVC"));
    assert_eq!(p.streams[1].language.as_deref(), Some("eng"));
    assert_eq!(p.streams[2].language.as_deref(), Some("ger"));
}

/// Matroska's default language is English: a muxer leaves an English
/// track's out (Sintel's official MKV's English subtitles).
#[test]
fn a_matroska_track_of_no_language_is_english_and_und_is_none() {
    let bytes = mkv(
        1000.0,
        &[
            track(17, "S_TEXT/UTF8", Some("ger"), None),
            track(17, "S_TEXT/UTF8", None, None),
            track(2, "A_AAC", Some("und"), None),
        ],
        false,
    );
    let len = bytes.len() as u64;
    let p = probe_reader(&mut Cursor::new(bytes), len).unwrap().read().expect("a matroska file");
    let languages: Vec<_> = p.streams.iter().map(|s| s.language.as_deref()).collect();
    assert_eq!(languages, [Some("ger"), Some("eng"), None]);
}

#[test]
fn a_matroska_file_whose_clusters_come_first_says_what_it_can() {
    // Its headers are past the media: not read, so nothing's known.
    let bytes = mkv(1000.0, &[track(1, "V_AV1", None, None)], true);
    let len = bytes.len() as u64;
    let p = probe_reader(&mut Cursor::new(bytes), len).unwrap().read().expect("a matroska file");
    assert_eq!(p.duration_secs, None);
    assert!(p.streams.is_empty());
}

use palantarr_probe::testing::{mp4_box as bx, mp4_titled};

fn mp4_track(handler: &[u8; 4], codec: &[u8; 4], lang: &str, size: Option<(u16, u16)>) -> Vec<u8> {
    let mut tkhd = vec![0u8; 84];
    if let Some((w, h)) = size {
        tkhd[76..78].copy_from_slice(&w.to_be_bytes());
        tkhd[80..82].copy_from_slice(&h.to_be_bytes());
    }
    let l: Vec<u16> = lang.bytes().map(|b| u16::from(b - 0x60)).collect();
    let packed = (l[0] << 10) | (l[1] << 5) | l[2];
    let mut mdhd = vec![0u8; 24];
    mdhd[20..22].copy_from_slice(&packed.to_be_bytes());
    let hdlr = [&[0u8; 8][..], handler, &[0u8; 12]].concat();
    let stsd = [&[0u8; 4][..], &1u32.to_be_bytes(), &bx(codec, &[0u8; 8])].concat();
    let stbl = bx(b"stbl", &bx(b"stsd", &stsd));
    let mdia = bx(b"mdia", &[bx(b"mdhd", &mdhd), bx(b"hdlr", &hdlr), bx(b"minf", &stbl)].concat());
    bx(b"trak", &[bx(b"tkhd", &tkhd), mdia].concat())
}

#[test]
fn an_mp4s_duration_and_streams_wherever_its_header_is() {
    let mut mvhd = vec![0u8; 100];
    mvhd[12..16].copy_from_slice(&1000u32.to_be_bytes());
    mvhd[16..20].copy_from_slice(&7_260_000u32.to_be_bytes());
    let moov = bx(
        b"moov",
        &[
            bx(b"mvhd", &mvhd),
            mp4_track(b"vide", b"avc1", "und", Some((1280, 720))),
            mp4_track(b"soun", b"mp4a", "fra", None),
        ]
        .concat(),
    );
    let ftyp = bx(b"ftyp", b"isom\0\0\0\0");
    let mdat = bx(b"mdat", &vec![0u8; 4096]);
    // The header after the media, as a camera writes it.
    let bytes = [ftyp, mdat, moov].concat();
    let len = bytes.len() as u64;
    let p = probe_reader(&mut Cursor::new(bytes), len).unwrap().read().expect("an mp4");
    assert_eq!(p.duration_secs, Some(7260.0));
    let kinds: Vec<_> = p.streams.iter().map(|s| s.kind).collect();
    assert_eq!(kinds, [Kind::Video, Kind::Audio]);
    assert_eq!((p.streams[0].width, p.streams[0].height), (Some(1280), Some(720)));
    assert_eq!(p.streams[0].codec.as_deref(), Some("avc1"));
    assert_eq!(p.streams[0].language, None, "und is no language");
    assert_eq!(p.streams[1].language.as_deref(), Some("fra"));
}

#[test]
fn an_mp4s_own_title() {
    let bytes = mp4_titled("Heat (1995)");
    let len = bytes.len() as u64;
    let p = probe_reader(&mut Cursor::new(bytes), len).unwrap().read().expect("an mp4");
    assert_eq!(p.title.as_deref(), Some("Heat (1995)"));
}

#[test]
fn what_isnt_a_known_container_is_unread_and_unknown() {
    for bytes in [b"plain text, not a video".to_vec(), vec![], vec![0x1A, 0x45]] {
        let len = bytes.len() as u64;
        assert_eq!(probe_reader(&mut Cursor::new(bytes.clone()), len).unwrap(), Probed::Unread(None), "{bytes:?}");
    }
}

/// A container known by its first bytes but not read says which it is.
#[test]
fn a_known_container_not_read_says_which() {
    let asf = [
        &[0x30, 0x26, 0xB2, 0x75, 0x8E, 0x66, 0xCF, 0x11, 0xA6, 0xD9, 0x00, 0xAA, 0x00, 0x62, 0xCE, 0x6C][..],
        &[0u8; 64],
    ]
    .concat();
    let flv = [&b"FLV\x01\x05\0\0\0\x09"[..], &[0u8; 64]].concat();
    for (bytes, kind) in [(asf, "wmv"), (flv, "flv"), (b"%PDF-1.7\n".to_vec(), "pdf")] {
        let len = bytes.len() as u64;
        assert_eq!(probe_reader(&mut Cursor::new(bytes), len).unwrap(), Probed::Unread(Some(kind)), "{kind}");
    }
}

#[test]
fn the_hash_is_the_size_and_the_words_of_its_first_and_last_64_kib() {
    let mut bytes = vec![0u8; 200 * 1024];
    bytes[..8].copy_from_slice(&5u64.to_le_bytes());
    let end = bytes.len();
    bytes[end - 8..].copy_from_slice(&7u64.to_le_bytes());
    // In the middle: not read.
    bytes[100 * 1024..100 * 1024 + 8].copy_from_slice(&99u64.to_le_bytes());
    let len = bytes.len() as u64;
    assert_eq!(hash(&mut Cursor::new(bytes), len).unwrap(), len + 5 + 7);
    // Overflow wraps.
    let mut big = vec![0u8; 128 * 1024];
    big[..8].copy_from_slice(&u64::MAX.to_le_bytes());
    let len = big.len() as u64;
    assert_eq!(hash(&mut Cursor::new(big), len).unwrap(), len.wrapping_add(u64::MAX));
}

/// Every file in `tests/files`, the fuzzer's finds (`fuzz-*`) among them.
#[test]
fn no_file_here_panics() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files");
    for entry in std::fs::read_dir(dir).unwrap() {
        let bytes = std::fs::read(entry.unwrap().path()).unwrap();
        let len = bytes.len() as u64;
        let _ = probe_reader(&mut Cursor::new(bytes.clone()), len);
        let _ = archive_reader(&mut Cursor::new(bytes.clone()), len);
        let _ = hash(&mut Cursor::new(bytes), len);
    }
}

#[test]
fn an_mp3_without_a_frame_count_runs_its_size_over_its_bitrate() {
    // MPEG-1 layer III frames at 128 kbit/s (44.1 kHz), no Xing frame: one
    // second is 16000 bytes.
    let frame = [&[0xFF, 0xFB, 0x90, 0x00][..], &[0u8; 413]].concat();
    let bytes: Vec<u8> = frame.iter().copied().cycle().take(16_000).collect();
    let len = bytes.len() as u64;
    let p = probe_reader(&mut Cursor::new(bytes), len).unwrap().read().expect("an mp3");
    assert_eq!(p.duration_secs, Some(1.0));
    assert_eq!(p.streams.iter().map(|s| s.kind).collect::<Vec<_>>(), [Kind::Audio]);
}

/// A reader that counts the bytes read from it, and the reads.
struct Counted<R> {
    inner: R,
    read: u64,
    calls: u64,
}

impl<R: std::io::Read> std::io::Read for Counted<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.read += n as u64;
        self.calls += 1;
        Ok(n)
    }
}

impl<R: std::io::Seek> std::io::Seek for Counted<R> {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        self.inner.seek(to)
    }
}

/// A comic's scanned page often holds what looks, at its start, like an
/// MPEG frame: the archive is still no audio file, and isn't read through.
#[test]
fn an_archive_is_no_audio_file_and_isnt_read_through() {
    let page = [&[0xFF, 0xFB, 0x90, 0x00][..], &[0x5Au8; 4 * 1024 * 1024]].concat();
    let rar = palantarr_probe::testing::rar5(&[palantarr_probe::testing::In("001.jpg", &page, false)]);
    let zip = palantarr_probe::testing::zip(&[palantarr_probe::testing::In("001.jpg", &page, false)]);
    for (kind, bytes) in [("zip", zip), ("rar", rar)] {
        let len = bytes.len() as u64;
        let mut r = Counted { inner: Cursor::new(bytes), read: 0, calls: 0 };
        assert!(probe_reader(&mut r, len).unwrap().read().is_none(), "{kind}");
        assert!(r.read < 64 * 1024, "{kind}: {} bytes read of {len}", r.read);
    }
}

/// What reads as an MPEG frame at its start, then megabytes that aren't:
/// `lofty` looks through it for the next frame, and that's read in blocks,
/// not a byte a call.
#[test]
fn a_file_taken_for_mp3_is_read_in_blocks() {
    let bytes = [&[0xFF, 0xFB, 0x90, 0x00][..], &[0x5Au8; 4 * 1024 * 1024]].concat();
    let len = bytes.len() as u64;
    let mut r = Counted { inner: Cursor::new(bytes), read: 0, calls: 0 };
    probe_reader(&mut r, len).unwrap();
    assert!(r.calls < 4096, "{} reads of {len} bytes", r.calls);
}

/// Bytes with no meaning (xorshift, `seed`'s): an encrypted or compressed
/// file's start.
fn noise(seed: u64, len: usize) -> Vec<u8> {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let words = std::iter::repeat_with(|| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x.to_le_bytes()
    });
    words.flatten().take(len).collect()
}

/// A signature or an encrypted header holds, sooner or later, four bytes
/// that read as an audio frame's header: with no frame after it, the file
/// is no audio.
#[test]
fn noise_that_holds_a_frames_header_is_no_audio_file() {
    let taken: Vec<u64> = (1..=400)
        .filter(|seed| {
            let bytes = noise(*seed, 256 * 1024);
            let len = bytes.len() as u64;
            probe_reader(&mut Cursor::new(bytes), len).unwrap().read().is_some()
        })
        .collect();
    assert!(taken.is_empty(), "{} of 400 taken for audio: {taken:?}", taken.len());
}

/// An MP3 by its tag, then nothing but what looks like the start of a frame:
/// looking for the next one stops, however long the file is.
#[test]
fn a_tagged_mp3_of_no_frames_isnt_read_through() {
    let tag = [&b"ID3\x04\0\0\0\0\0\0"[..], &[0xFF, 0xFB, 0x90, 0x00]].concat();
    let bytes: Vec<u8> = tag.into_iter().chain([0xFF, 0xFB, 0x90, 0x5A].into_iter().cycle().take(8 << 20)).collect();
    let len = bytes.len() as u64;
    let mut r = Counted { inner: Cursor::new(bytes), read: 0, calls: 0 };
    probe_reader(&mut r, len).unwrap();
    assert!(r.read < 80 << 20, "{} bytes read of {len}", r.read);
}

/// An AAC file as a stream of ADTS frames, one right after another.
#[test]
fn aac_frames_one_after_another_are_an_audio_file() {
    // Its 13 bits of length, over three bytes, say 200.
    let frame = [&[0xFF, 0xF1, 0x50, 0x80, 0x19, 0x1F, 0xFC][..], &[0x21u8; 193]].concat();
    let audio = |bytes: Vec<u8>| {
        let len = bytes.len() as u64;
        probe_reader(&mut Cursor::new(bytes), len).unwrap().read().and_then(|p| p.streams[0].codec.clone())
    };
    assert_eq!(audio(frame.repeat(20)).as_deref(), Some("aac"));
    assert_eq!(audio([&frame[..], &[0u8; 4000]].concat()), None, "one frame, then nothing like it");
}
