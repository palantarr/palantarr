//! How much of a file is read to say what it is: a little, whatever it
//! holds and however long it is. A library's files are read over a network,
//! and a reader that looks for something to a file's end, or goes back over
//! it, holds a whole scan up.
#![allow(clippy::unwrap_used)]

use std::io::{self, Read, Seek, SeekFrom};

use palantarr_probe::{archive_reader, broken_reader, cover_reader, hash, probe_reader, read_entry_reader};

/// The files' length: a disc's image, or a long film.
const LEN: u64 = 8 << 30;
/// The most read of one: tags with their cover art, a zip's directory.
const READ_MAX: u64 = 80 << 20;
/// The most reads of one: each may be a round trip.
const CALLS_MAX: u64 = 16_384;

/// A file `LEN` bytes long that starts `head` and goes on as `rest`, over
/// and over, and how much of it was read.
struct Long<'a> {
    head: &'a [u8],
    rest: &'a [u8],
    at: u64,
    read: u64,
    calls: u64,
}

impl Read for Long<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.calls += 1;
        // Told at once, not after reading the file through.
        if self.read > READ_MAX || self.calls > CALLS_MAX {
            return Err(io::Error::other("too much read"));
        }
        let from = match usize::try_from(self.at) {
            Ok(at) if at < self.head.len() => &self.head[at..],
            _ => &self.rest[(self.at % self.rest.len() as u64) as usize..],
        };
        let left = usize::try_from(LEN.saturating_sub(self.at)).unwrap_or(usize::MAX);
        let n = buf.len().min(from.len()).min(left);
        buf[..n].copy_from_slice(&from[..n]);
        self.at += n as u64;
        self.read += n as u64;
        Ok(n)
    }
}

impl Seek for Long<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let to = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::End(by) => LEN.checked_add_signed(by),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
        };
        self.at = to.ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        Ok(self.at)
    }
}

fn noise(len: usize) -> Vec<u8> {
    let mut x = 0x9E37_79B9_7F4A_7C15_u64;
    let words = std::iter::repeat_with(|| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x.to_le_bytes()
    });
    words.flatten().take(len).collect()
}

/// How a file may start: every file here, and what else a reader goes by.
fn heads() -> Vec<(String, Vec<u8>)> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/files");
    let mut heads: Vec<(String, Vec<u8>)> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            (entry.file_name().to_string_lossy().into_owned(), std::fs::read(entry.path()).unwrap())
        })
        .collect();
    let magics: [(&str, &[u8]); 17] = [
        ("nothing known", b"\x01\x02\x03\x04"),
        ("an MPEG frame", &[0xFF, 0xFB, 0x90, 0x00]),
        ("an ADTS frame", &[0xFF, 0xF1, 0x50, 0x80, 0x19, 0x1F, 0xFC]),
        ("an ID3 tag", b"ID3\x04\0\0\0\0\x02\x01"),
        ("an ID3 tag as long as they get", b"ID3\x04\0\0\x7F\x7F\x7F\x7F"),
        ("an APE tag", b"APETAGEX\xD0\x07\0\0\xFF\xFF\xFF\x7F\xFF\xFF\0\0"),
        ("FLAC", b"fLaC\0\0\0\x22"),
        ("Ogg", b"OggS\0\x02"),
        ("WAVE", b"RIFF\xFF\xFF\xFF\x7FWAVEfmt "),
        ("AIFF", b"FORM\x7F\xFF\xFF\xFFAIFFCOMM"),
        ("AVI", b"RIFF\xFF\xFF\xFF\x7FAVI LIST"),
        ("Matroska", b"\x1A\x45\xDF\xA3\x01\0\0\0\0\0\0\x23"),
        ("MP4", b"\0\0\0\x18ftypisom"),
        ("a program stream", b"\0\0\x01\xBA\x44\0\x04\0\x04\x01\x89\xC3\xF8"),
        ("zip", b"PK\x03\x04\x14\0"),
        ("RAR 4", b"Rar!\x1A\x07\0"),
        ("RAR 5", b"Rar!\x1A\x07\x01\0"),
    ];
    heads.extend(magics.map(|(name, head)| (name.to_owned(), head.to_vec())));
    heads.push(("7z".to_owned(), b"7z\xBC\xAF\x27\x1C\0\x04".to_vec()));
    heads
}

/// What may follow, the likeliest to be taken for more of the same among it.
fn rests() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("noise", noise(1 << 20)),
        ("nothing", vec![0; 1 << 16]),
        ("ones", vec![0xFF; 1 << 16]),
        ("frame headers", [0xFF, 0xFB, 0x90, 0x5A].repeat(1 << 14)),
        ("zip signatures", b"PK\x05\x06PK\x01\x02".repeat(1 << 13)),
        ("transport packets", [&[0x47u8, 0x1F, 0xFF, 0x10][..], &[0xFF; 184]].concat().repeat(512)),
        ("pack headers", b"\0\0\x01\xBA\x44\0\x04\0\x04\x01\x89\xC3\xF8\0".repeat(1 << 12)),
        ("page headers", b"OggS\0\0\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF".repeat(1 << 12)),
    ]
}

type Reader = fn(&mut Long) -> io::Result<()>;

#[test]
fn a_little_of_a_file_is_read_whatever_it_holds() {
    let readers: [(&str, Reader); 6] = [
        ("probe", |r| probe_reader(r, LEN).map(drop)),
        ("archive", |r| archive_reader(r, LEN).map(drop)),
        ("entry", |r| read_entry_reader(r, LEN, "ComicInfo.xml").map(drop)),
        ("cover", |r| cover_reader(r, LEN).map(drop)),
        ("broken", |r| broken_reader(r, LEN).map(drop)),
        ("hash", |r| hash(r, LEN).map(drop)),
    ];
    let (heads, rests) = (heads(), rests());
    let mut over = Vec::new();
    for (start, head) in &heads {
        for (then, rest) in &rests {
            for (reader, run) in &readers {
                let mut file = Long { head, rest, at: 0, read: 0, calls: 0 };
                // What it says of such a file is other tests' business.
                let _ = run(&mut file);
                if file.read > READ_MAX || file.calls > CALLS_MAX {
                    over.push(format!("{reader}: {start}, then {then}: {} MiB, {} reads", file.read >> 20, file.calls));
                }
            }
        }
    }
    assert!(over.is_empty(), "read too much of {LEN} bytes:\n{}", over.join("\n"));
}
