//! Real files (`tests/files`, made by ffmpeg from its test sources): what
//! this reads of them is what ffprobe does.
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use palantarr_probe::{Kind, Probed, Tags, probe, probe_reader, testing::real};

/// A stream: its kind, codec, width, height and language.
type Said = (Kind, Option<String>, Option<u32>, Option<u32>, Option<String>);

fn summary(name: &str) -> (u64, Vec<Said>) {
    let p = read(name);
    let ms = (p.duration_secs.expect("a duration") * 1000.0).round() as u64;
    (ms, p.streams.into_iter().map(|s| (s.kind, s.codec, s.width, s.height, s.language)).collect())
}

fn read(name: &str) -> palantarr_probe::Probe {
    probe(&real(name)).unwrap().read().unwrap_or_else(|| panic!("{name} isn't read"))
}

#[test]
fn matroska_with_two_audio_languages() {
    let (ms, streams) = summary("two-audio.mkv");
    assert_eq!(ms, 3023);
    assert_eq!(
        streams,
        [
            (Kind::Video, Some("V_MPEG4/ISO/AVC".into()), Some(320), Some(240), None),
            (Kind::Audio, Some("A_AAC".into()), None, None, Some("eng".into())),
            (Kind::Audio, Some("A_AAC".into()), None, None, Some("ger".into())),
        ]
    );
}

#[test]
fn webm_video_alone() {
    let (ms, streams) = summary("video-only.webm");
    assert_eq!(ms, 2000);
    assert_eq!(streams, [(Kind::Video, Some("V_VP9".into()), Some(160), Some(120), None)]);
}

#[test]
fn mp4_with_its_header_first_or_last() {
    for (name, language) in [("header-first.mp4", None), ("header-last.mp4", Some("fra".to_string()))] {
        let (ms, streams) = summary(name);
        assert_eq!(ms, 3000, "{name}");
        assert_eq!(
            streams,
            [
                (Kind::Video, Some("avc1".into()), Some(320), Some(240), None),
                (Kind::Audio, Some("mp4a".into()), None, None, language),
            ],
            "{name}"
        );
    }
    // They are what their names say.
    let at = |name: &str, kind: &[u8]| std::fs::read(real(name)).unwrap().windows(4).position(|w| w == kind).unwrap();
    assert!(at("header-first.mp4", b"moov") < at("header-first.mp4", b"mdat"));
    assert!(at("header-last.mp4", b"moov") > at("header-last.mp4", b"mdat"));
}

/// Audio (`tagged.*`): one second of sine (silence for the FLAC), tagged
/// the same, by ffmpeg 9.0.2 in a container: an MP3 with ID3v2.3, FLAC and
/// Ogg Opus with Vorbis comments, an M4A with MP4 atoms.
#[test]
fn an_audio_files_own_tags_and_duration() {
    let want = Tags {
        artist: Some("The Test Tones".into()),
        album_artist: Some("Various Tones".into()),
        album: Some("Sine Sessions".into()),
        track: Some(3),
        disc: Some(1),
        year: Some(1987),
    };
    for name in ["tagged.mp3", "tagged.flac", "tagged.opus", "tagged.m4a"] {
        let p = read(name);
        assert_eq!(p.title.as_deref(), Some("Sine at Dawn"), "{name}");
        assert_eq!(p.tags, want, "{name}");
        let secs = p.duration_secs.unwrap_or_else(|| panic!("{name}: no duration"));
        assert!((secs - 1.0).abs() < 0.2, "{name}: {secs}");
        assert_eq!(p.streams.iter().map(|s| s.kind).collect::<Vec<_>>(), [Kind::Audio], "{name}");
    }
}

/// Fuzzing-style: every truncation of each audio file, and each with any
/// one byte dropped or flipped, probes or doesn't without panicking; an
/// AVI's and a transport or program stream's, through their headers (their
/// first 2 KiB: two packets' program tables, a sequence header).
#[test]
fn no_damaged_file_panics() {
    let audio = ["tagged.mp3", "tagged.flac", "tagged.opus", "tagged.m4a"].map(|n| (n, usize::MAX));
    let video = ["xvid.avi", "h264.ts", "hevc.m2ts", "mpeg2.ts", "mpeg1.mpg", "mpeg2.vob"].map(|n| (n, 2048));
    for (name, through) in audio.into_iter().chain(video) {
        let bytes = std::fs::read(real(name)).unwrap();
        for at in 0..=bytes.len().min(through) {
            let mut damaged = vec![bytes[..at].to_vec()];
            if at < bytes.len() {
                let mut dropped = bytes.clone();
                dropped.remove(at);
                let mut flipped = bytes.clone();
                flipped[at] ^= 0xFF;
                damaged.extend([dropped, flipped]);
            }
            for d in damaged {
                let len = d.len() as u64;
                let _ = probe_reader(&mut std::io::Cursor::new(d), len);
            }
        }
    }
}

#[test]
fn a_matroska_files_own_title() {
    assert_eq!(read("titled.mkv").title.as_deref(), Some("Heat (1995)"));
    assert_eq!(read("two-audio.mkv").title, None);
}

/// `xvid.avi`: two frames of 640x480 at 1 fps, XviD, with MP2 audio.
#[test]
fn avi_with_its_streams() {
    let (ms, streams) = summary("xvid.avi");
    assert_eq!(ms, 2000);
    assert_eq!(
        streams,
        [
            (Kind::Video, Some("XVID".into()), Some(640), Some(480), None),
            (Kind::Audio, Some("mp2".into()), None, None, None),
        ]
    );
}

/// MPEG transport streams, 188-byte packets and a Blu-ray's 192: their
/// streams by the program map, each video's size by its sequence header,
/// and how long they run by their first and last timestamps (to a frame or
/// so of ffprobe's).
#[test]
fn transport_streams_with_their_streams() {
    let video = |codec: &str, w, h| (Kind::Video, Some(codec.into()), Some(w), Some(h), None);
    let audio = |codec: &str, l: Option<&str>| (Kind::Audio, Some(codec.into()), None, None, l.map(str::to_owned));
    let cases: [(&str, f64, Vec<Said>); 3] = [
        ("h264.ts", 2.048, vec![video("h264", 1920, 1080), audio("aac", Some("eng"))]),
        ("hevc.m2ts", 2.008, vec![video("hevc", 1280, 720), audio("ac3", Some("ger"))]),
        ("mpeg2.ts", 0.2, vec![video("mpeg2video", 720, 576)]),
    ];
    for (name, secs, want) in cases {
        let p = read(name);
        let streams: Vec<Said> =
            p.streams.into_iter().map(|s| (s.kind, s.codec, s.width, s.height, s.language)).collect();
        assert_eq!(streams, want, "{name}");
        let ran = p.duration_secs.unwrap_or_else(|| panic!("{name}: no duration"));
        assert!((ran - secs).abs() <= 0.25, "{name}: {ran}, not {secs}");
    }
}

/// MPEG program streams: `mpeg1.mpg` (MPEG-1's, two seconds of 320x240
/// video with MP2 audio) and `mpeg2.vob` (a DVD's, one of 176x144 MPEG-2
/// video with AC-3 in its private stream). Read as video, not as their
/// audio's frames.
#[test]
fn program_streams_with_their_streams() {
    let video = |codec: &str, w, h| (Kind::Video, Some(codec.into()), Some(w), Some(h), None);
    let audio = |codec: &str| (Kind::Audio, Some(codec.into()), None, None, None);
    let cases: [(&str, f64, Vec<Said>); 2] = [
        ("mpeg1.mpg", 1.99, vec![video("mpeg1video", 320, 240), audio("mp2")]),
        ("mpeg2.vob", 1.006, vec![video("mpeg2video", 176, 144), audio("ac3")]),
    ];
    for (name, secs, want) in cases {
        let p = read(name);
        let streams: Vec<Said> =
            p.streams.into_iter().map(|s| (s.kind, s.codec, s.width, s.height, s.language)).collect();
        assert_eq!(streams, want, "{name}");
        let ran = p.duration_secs.unwrap_or_else(|| panic!("{name}: no duration"));
        assert!((ran - secs).abs() <= 0.25, "{name}: {ran}, not {secs}");
    }
}

/// What isn't read says what it is, where its first bytes say.
#[test]
fn what_isnt_read_says_what_it_is() {
    assert_eq!(probe(&real("comic.cb7")).unwrap(), Probed::Unread(Some("7z")));
    assert_eq!(probe(&real("broken-name.zip")).unwrap(), Probed::Unread(Some("zip")));
}
