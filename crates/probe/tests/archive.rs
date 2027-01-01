//! What an archive holds, from its directory: zips built here byte by byte.
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use std::io::Cursor;

use palantarr_probe::testing::{In, crc32 as crc, real, zip};
use palantarr_probe::{ComicInfo, archive_reader};

fn read(bytes: Vec<u8>) -> Option<palantarr_probe::Archive> {
    let len = bytes.len() as u64;
    archive_reader(&mut Cursor::new(bytes), len).unwrap()
}

#[test]
fn a_zips_entries_their_folders_sizes_and_crcs() {
    let rom = b"not really a rom, but bytes all the same";
    let a = read(zip(&[
        In("Nosferatu (1922)/", b"", false),
        In("Nosferatu (1922)/disc1/movie.mkv", b"video", false),
        In("Chrono Trigger (USA).sfc", rom, true),
    ]))
    .expect("a zip");
    let names: Vec<_> = a.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["Nosferatu (1922)/disc1/movie.mkv", "Chrono Trigger (USA).sfc"], "folders aren't entries");
    assert_eq!((a.entries[1].size, a.entries[1].crc32), (rom.len() as u64, Some(crc(rom))));
    assert_eq!(a.comic_info, None);
}

#[test]
fn a_cbzs_comicinfo_stored_or_deflated() {
    let xml = br#"<?xml version="1.0"?>
<ComicInfo><Title>The Pit &amp; the Pendulum</Title><Series>Pioneer Tales</Series><Number>3</Number>
<Volume>1</Volume><Year>1987</Year><Publisher>Some Press</Publisher><Web>https://example.com/issue/3</Web>
<AgeRating>Mature 17+</AgeRating></ComicInfo>"#;
    let want = ComicInfo {
        series: Some("Pioneer Tales".into()),
        number: Some("3".into()),
        volume: Some("1".into()),
        title: Some("The Pit & the Pendulum".into()),
        year: Some(1987),
        publisher: Some("Some Press".into()),
        web: Some("https://example.com/issue/3".into()),
        age_rating: Some("Mature 17+".into()),
        front_cover: None,
    };
    for deflated in [false, true] {
        let a = read(zip(&[In("001.jpg", b"jpeg", false), In("ComicInfo.xml", xml, deflated)])).expect("a cbz");
        assert_eq!(a.comic_info.as_ref(), Some(&want), "deflated: {deflated}");
    }
}

/// A comic's cover (`covers.json`): zips of its entries, each a name and
/// its bytes as text.
#[test]
fn a_cbzs_cover_is_comicinfos_front_cover_else_its_first_page() {
    #[derive(serde::Deserialize)]
    struct Case {
        case: String,
        entries: Vec<(String, String)>,
        #[serde(default)]
        deflated: bool,
        cover: Option<String>,
    }
    let cases: Vec<Case> = serde_json::from_str(include_str!("covers.json")).unwrap();
    for c in cases {
        let entries: Vec<In> = c.entries.iter().map(|(n, b)| In(n, b.as_bytes(), c.deflated)).collect();
        let bytes = zip(&entries);
        let len = bytes.len() as u64;
        let cover = palantarr_probe::cover_reader(&mut Cursor::new(bytes), len).unwrap();
        assert_eq!(cover.map(|b| String::from_utf8(b).unwrap()), c.cover, "{}", c.case);
    }
}

#[test]
fn what_isnt_a_zip_or_rar_has_no_cover_and_rar_extracts_pages() {
    assert_eq!(palantarr_probe::cover_reader(&mut Cursor::new(b"plain text".to_vec()), 10).unwrap(), None);
    let cover = palantarr_probe::cover(&real("comic-rar5.cbr")).unwrap();
    assert_eq!(cover.as_deref(), Some(b"page one, not really a jpeg".as_slice()), "RAR5 cover is unpacked");
    let arch = palantarr_probe::archive(&real("comic-rar5.cbr")).unwrap().unwrap();
    let pages = palantarr_probe::pages(&arch.entries);
    let page = palantarr_probe::read_entry(&real("comic-rar5.cbr"), pages[0]).unwrap();
    assert_eq!(page.as_deref(), Some(b"page one, not really a jpeg".as_slice()));
}

#[test]
fn a_cb7s_cover_and_pages_are_unpacked() {
    let cover = palantarr_probe::cover(&real("comic.cb7")).unwrap();
    assert_eq!(cover.as_deref(), Some(PAGE_ONE), "7z cover is unpacked");
    let arch = palantarr_probe::archive(&real("comic.cb7")).unwrap().unwrap();
    let pages = palantarr_probe::pages(&arch.entries);
    let page = palantarr_probe::read_entry(&real("comic.cb7"), pages[0]).unwrap();
    assert_eq!(page.as_deref(), Some(PAGE_ONE));
    assert_eq!(palantarr_probe::read_entry(&real("comic.cb7"), "missing.jpg").unwrap(), None);

    // Damaged where the pages are packed: an error, not a page there isn't.
    let mut damaged = std::fs::read(real("comic.cb7")).unwrap();
    damaged[40..80].fill(0xff);
    let len = damaged.len() as u64;
    let read = palantarr_probe::read_entry_reader(&mut std::io::Cursor::new(damaged), len, pages[0]);
    assert!(read.is_err(), "{read:?}");
}

#[test]
fn what_isnt_a_zip_is_none_and_a_broken_one_says_what_it_can() {
    assert!(read(b"plain text".to_vec()).is_none());
    assert!(read(vec![]).is_none());
    // Its directory cut off: a zip, holding nothing that can be read.
    let mut cut = zip(&[In("a.sfc", b"rom", false)]);
    cut.truncate(cut.len() - 30);
    assert!(read(cut).is_none_or(|a| a.entries.is_empty()));
    // A ComicInfo that doesn't inflate is none.
    let mut bad = zip(&[In("ComicInfo.xml", b"<ComicInfo><Series>X</Series></ComicInfo>", true)]);
    let data = 30 + "ComicInfo.xml".len();
    bad[data..data + 6].copy_from_slice(&[0xFF; 6]);
    assert_eq!(read(bad).expect("a zip").comic_info, None);
}

#[test]
fn a_zips_damaged_entry_is_none_while_untouched_and_whole_entries_come_back() {
    let mut damaged = zip(&[In("001.jpg", b"first page", false), In("002.jpg", b"second page", false)]);
    damaged[30 + "001.jpg".len()] ^= 0xFF;
    let len = damaged.len() as u64;
    assert_eq!(palantarr_probe::read_entry_reader(&mut Cursor::new(&damaged), len, "001.jpg").unwrap(), None);
    assert_eq!(
        palantarr_probe::read_entry_reader(&mut Cursor::new(&damaged), len, "002.jpg").unwrap().as_deref(),
        Some(b"second page".as_slice())
    );

    let whole = zip(&[In("stored.jpg", b"stored bytes", false), In("deflated.jpg", b"deflated bytes", true)]);
    let whole_len = whole.len() as u64;
    assert_eq!(
        palantarr_probe::read_entry_reader(&mut Cursor::new(&whole), whole_len, "stored.jpg").unwrap().as_deref(),
        Some(b"stored bytes".as_slice())
    );
    assert_eq!(
        palantarr_probe::read_entry_reader(&mut Cursor::new(&whole), whole_len, "deflated.jpg").unwrap().as_deref(),
        Some(b"deflated bytes".as_slice())
    );
}

#[test]
fn a_zips_damaged_cover_is_none() {
    let mut damaged = zip(&[In("001.jpg", b"first page", false), In("002.jpg", b"second page", false)]);
    damaged[30 + "001.jpg".len()] ^= 0xFF;
    let len = damaged.len() as u64;
    assert_eq!(palantarr_probe::cover_reader(&mut Cursor::new(&damaged), len).unwrap(), None);
}

#[test]
fn a_built_rar5s_entries_and_comicinfo() {
    use palantarr_probe::testing::rar5;
    let xml = b"<ComicInfo><Series>Pioneer Tales</Series><Number>3</Number></ComicInfo>";
    let a = read(rar5(&[In("001.jpg", b"jpeg", false), In("ComicInfo.xml", xml, false)])).expect("a rar");
    let names: Vec<_> = a.entries.iter().map(|e| (e.name.as_str(), e.size, e.crc32)).collect();
    assert_eq!(names, [("001.jpg", 4, Some(crc(b"jpeg"))), ("ComicInfo.xml", xml.len() as u64, Some(crc(xml)))]);
    assert_eq!(a.comic_info.and_then(|c| c.series).as_deref(), Some("Pioneer Tales"));
}

// ── Real archives ───────────────────────────────────────────────────────────
//
// `tests/files`: one folder (`Pioneer Tales 003`: two pages, `Café.txt` for a
// name outside ASCII, a `ComicInfo.xml`) archived in a container by rar 6.00
// (Debian bullseye's) as RAR4 (`-ma4`) and RAR5 (`-ma5`), stored (`-m0`, the
// `comic-*.cbr`) and compressed (`-m5`), and with its headers encrypted
// (`-hp`); and by p7zip 16.02 (`comic.cb7`, its defaults: solid LZMA2, the
// header compressed). The `solid-*.rar`: by rar 6.23 (the same packages),
// `-m5 -s -ds`, the four files in order (so `ComicInfo.xml` unpacks from the
// stream's start), and `solid-large-rar5.rar` with a 2 MiB `000.jpg` first.

const PAGE_ONE: &[u8] = b"page one, not really a jpeg";

fn pioneer_tales() -> ComicInfo {
    ComicInfo {
        series: Some("Pioneer Tales".into()),
        number: Some("3".into()),
        title: Some("The Pit & the Pendulum".into()),
        year: Some(1987),
        ..Default::default()
    }
}

/// The archive `name`, its entries' names and first page held to what was
/// archived.
fn listed(name: &str) -> palantarr_probe::Archive {
    let a = palantarr_probe::archive(&real(name)).unwrap().unwrap_or_else(|| panic!("{name} isn't read"));
    let mut names: Vec<_> = a.entries.iter().map(|e| e.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "Pioneer Tales 003/001.jpg",
            "Pioneer Tales 003/002.jpg",
            "Pioneer Tales 003/Café.txt",
            "Pioneer Tales 003/ComicInfo.xml"
        ],
        "{name}: folders aren't entries"
    );
    let page = a.entries.iter().find(|e| e.name.ends_with("001.jpg")).unwrap();
    assert_eq!((page.size, page.crc32), (PAGE_ONE.len() as u64, Some(crc(PAGE_ONE))), "{name}");
    a
}

#[test]
fn a_cbrs_entries_and_its_comicinfo_stored() {
    for name in ["comic-rar4.cbr", "comic-rar5.cbr"] {
        assert_eq!(listed(name).comic_info, Some(pioneer_tales()), "{name}");
    }
}

#[test]
fn a_compressed_rars_entries_and_its_comicinfo() {
    for name in ["compressed-rar4.rar", "compressed-rar5.rar"] {
        assert_eq!(listed(name).comic_info, Some(pioneer_tales()), "{name}");
    }
}

#[test]
fn a_solid_rars_comicinfo_unpacked_from_its_streams_start() {
    for name in ["solid-rar4.rar", "solid-rar5.rar"] {
        assert_eq!(listed(name).comic_info, Some(pioneer_tales()), "{name}");
    }
}

#[test]
fn a_solid_rars_comicinfo_after_a_large_entry_isnt_unpacked() {
    let a = palantarr_probe::archive(&real("solid-large-rar5.rar")).unwrap().unwrap();
    assert_eq!(a.entries.len(), 5);
    assert_eq!(a.comic_info, None);
}

#[test]
fn a_rar_whose_headers_are_encrypted_is_one_saying_nothing() {
    for name in ["headers-encrypted-rar4.rar", "headers-encrypted-rar5.rar"] {
        assert_eq!(palantarr_probe::archive(&real(name)).unwrap(), Some(Default::default()), "{name}");
    }
}

#[test]
fn a_cb7s_entries_and_its_comicinfo() {
    assert_eq!(listed("comic.cb7").comic_info, Some(pioneer_tales()));
}

/// Fuzzing-style: every truncation of each archive, and each with any one
/// byte dropped or flipped, reads (its entries and its cover) or doesn't
/// without panicking.
#[test]
fn no_damaged_archive_panics() {
    for name in [
        "comic-rar4.cbr",
        "comic-rar5.cbr",
        "compressed-rar4.rar",
        "compressed-rar5.rar",
        "solid-rar4.rar",
        "solid-rar5.rar",
        "solid-large-rar5.rar",
        "headers-encrypted-rar4.rar",
        "headers-encrypted-rar5.rar",
        "comic.cb7",
    ] {
        let bytes = std::fs::read(real(name)).unwrap();
        for at in 0..=bytes.len() {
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
                let _ = palantarr_probe::cover_reader(&mut Cursor::new(d.clone()), len);
                let _ = read(d);
            }
        }
    }
}
