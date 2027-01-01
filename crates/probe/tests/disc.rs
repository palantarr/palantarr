//! Whether a disc can be read, told by its streams.
#![allow(clippy::unwrap_used)]

use std::io::Cursor;

use palantarr_probe::disc::{Disc, disc, reader};
use palantarr_probe::testing::{clear_units, dvd_blocks, encrypted_units, udf};

/// The disc of `files`, as its folder says it and as its image does: the same.
fn told(name: &str, files: &[(&str, &[u8])]) -> Disc {
    let at = std::env::temp_dir().join(format!("probe-disc-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&at);
    for (path, bytes) in files {
        std::fs::create_dir_all(at.join(path).parent().unwrap()).unwrap();
        std::fs::write(at.join(path), bytes).unwrap();
    }
    let folder = disc(&at.join(files[0].0.split('/').next().unwrap())).unwrap().expect("a disc");
    assert_eq!(disc(&at).unwrap().as_ref(), Some(&folder), "by the folder it's in");
    for bluray in [true, false] {
        let image = udf(files, bluray);
        let len = image.len() as u64;
        assert_eq!(reader(&mut Cursor::new(&image), len).unwrap().as_ref(), Some(&folder), "bluray {bluray}");
        std::fs::write(at.join("whole.iso"), &image).unwrap();
        assert_eq!(disc(&at.join("whole.iso")).unwrap().as_ref(), Some(&folder));
    }
    std::fs::remove_dir_all(&at).unwrap();
    folder
}

#[test]
fn a_stream_in_the_clear_is_read_whatever_lies_beside_it() {
    let (film, menu) = (clear_units(40), clear_units(1));
    let files: [(&str, &[u8]); 5] = [
        ("BDMV/index.bdmv", b"INDX0200"),
        ("BDMV/STREAM/00000.m2ts", &film),
        ("BDMV/STREAM/00001.m2ts", &menu),
        ("AACS/Unit_Key_RO.inf", b"left behind"),
        ("BDSVM/00000.svm", b"and this"),
    ];
    let disc = told("clear", &files);
    assert!(disc.playable());
    assert_eq!(disc.unreadable(), None);
}

#[test]
fn an_encrypted_one_isnt_with_no_folder_that_says_so() {
    let film = encrypted_units(40);
    let disc = told("encrypted", &[("BDMV/index.bdmv", b"INDX0200"), ("BDMV/STREAM/00000.m2ts", &film)]);
    assert!(!disc.playable());
    assert_eq!(disc.unreadable().unwrap(), "its video is encrypted");
}

#[test]
fn a_mixed_one_names_what_cant_be_read() {
    let (clear, encrypted) = (clear_units(9), encrypted_units(9));
    let files: [(&str, &[u8]); 7] = [
        ("BDMV/STREAM/00000.m2ts", &clear),
        ("BDMV/STREAM/00001.m2ts", &encrypted),
        ("BDMV/STREAM/00002.m2ts", b""),
        ("BDMV/STREAM/00003.m2ts", &encrypted),
        ("BDMV/STREAM/00004.m2ts", &encrypted),
        ("BDMV/STREAM/00005.m2ts", &encrypted),
        ("BDMV/STREAM/00006.m2ts", &encrypted),
    ];
    assert!(told("mixed", &files).playable());
    assert_eq!(
        told("mixed", &files).unreadable().unwrap(),
        "00001.m2ts, 00003.m2ts, 00004.m2ts and 2 more are encrypted; 00002.m2ts is damaged or cut short"
    );
    assert_eq!(told("two", &files[..2]).unreadable().unwrap(), "00001.m2ts is encrypted");
}

#[test]
fn a_cut_one_isnt_called_encrypted() {
    let clear = clear_units(3);
    // Cut in a packet, its rest missing: what's there is in the clear.
    let short = told("short", &[("BDMV/STREAM/00000.m2ts", &clear[..7000])]);
    assert_eq!((short.playable(), short.unreadable()), (true, None));
    // Its place kept, its bytes never come.
    let mut hollow = clear.clone();
    hollow[1000..].fill(0);
    for bytes in [&hollow[..], &[0; 6144 * 2], &clear[..100], b""] {
        let cut = told("cut", &[("BDMV/STREAM/00000.m2ts", bytes)]);
        assert!(!cut.playable());
        assert_eq!(cut.unreadable().unwrap(), "its video is damaged or cut short");
    }
    let both = told("both", &[("BDMV/STREAM/1.m2ts", &[0; 6144]), ("BDMV/STREAM/2.m2ts", &encrypted_units(1))]);
    assert_eq!(both.unreadable().unwrap(), "2.m2ts is encrypted; 1.m2ts is damaged or cut short");
}

#[test]
fn a_dvd_is_told_by_its_blocks_own_mark_wherever_it_starts() {
    let (plain, scrambled) = (dvd_blocks(100, false), dvd_blocks(60, true));
    let begins_plain = [&plain[..], &scrambled].concat();
    let dvd = |name: &str, film: &[u8]| {
        told(
            name,
            &[
                ("VIDEO_TS/VIDEO_TS.IFO", b"DVDVIDEO-VMG"),
                ("VIDEO_TS/VIDEO_TS.VOB", b""),
                ("VIDEO_TS/VTS_01_1.VOB", film),
            ],
        )
    };
    assert_eq!(dvd("dvd", &plain).unreadable(), None);
    assert_eq!(dvd("css", &begins_plain).unreadable().unwrap(), "its video is encrypted");
    assert_eq!(dvd("holes", &[0; 2048 * 4]).unreadable().unwrap(), "its video is damaged or cut short");
}

#[test]
fn a_menu_in_the_clear_is_no_film_and_a_few_bad_packets_are_no_fault() {
    let (menu, film) = (dvd_blocks(20, false), dvd_blocks(60, true));
    let disc = told("menu", &[("VIDEO_TS/VIDEO_TS.VOB", &menu), ("VIDEO_TS/VTS_01_1.VOB", &film)]);
    assert!(!disc.playable());
    assert_eq!(disc.unreadable().unwrap(), "VTS_01_1.VOB is encrypted");

    let mut film = clear_units(9);
    for packet in [0, 3, 40, 41] {
        film[packet * 192 + 4] = 0;
    }
    assert_eq!(told("bad", &[("BDMV/STREAM/00000.m2ts", &film)]).unreadable(), None);
}

#[test]
fn what_is_no_disc_says_nothing_and_a_broken_image_ends() {
    let read = |bytes: &[u8]| reader(&mut Cursor::new(bytes), bytes.len() as u64).unwrap();
    assert_eq!(read(b""), None);
    assert_eq!(read(&vec![7; 700 * 2048]), None);
    assert_eq!(read(&udf(&[("readme.txt", b"hello")], true)), None);
    // Any byte of its directory changed, or cut anywhere: an answer or none, never a panic or a wait.
    let whole = udf(&[("BDMV/STREAM/00000.m2ts", &clear_units(1))], true);
    for at in 256 * 2048..310 * 2048 {
        if whole[at] == 0 {
            continue;
        }
        let mut bent = whole.clone();
        bent[at] = 0xFF;
        read(&bent);
    }
    for end in (0..whole.len()).step_by(1000) {
        read(&whole[..end]);
    }
}
