//! CHDs as chdman (mame-tools) makes them, of the corpus's made discs:
//! `tests/files`, whose sources `sources` writes.
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

#[allow(dead_code)] // the corpus's
mod make;

use std::path::Path;

use make::{Disc, Kept};
use palantarr_plugin_palantarr_fingerprinter::tag_file;
use palantarr_sdk::UntaggedFile;

fn disc(system: &str, boot: &str, file: (&str, &str), kept: Kept) -> Vec<u8> {
    let files = [(file.0.to_owned(), file.1.to_owned())].into();
    Disc { boot: boot.into(), system: Some(system.into()), files, kept }.bytes()
}

/// `cargo test --test chd -- --ignored` with `CHD_SOURCES` a folder, then in it:
/// `chdman createcd -i cd.cue -o chdman-cd.chd` (and `-c none`, `-c cdzl`, `-c cdfl`),
/// `chdman createdvd -i dvd.iso -o chdman-dvd.chd` and `chdman createcd -i gd.gdi -o chdman-gd.chd`.
#[test]
#[ignore = "writes the sources of tests/files"]
fn sources() {
    let to = std::env::var("CHD_SOURCES").unwrap();
    let put = |name: &str, bytes: &[u8]| std::fs::write(Path::new(&to).join(name), bytes).unwrap();
    let ps1 = ("SYSTEM.CNF;1", "BOOT = cdrom:\\MADE_000.01;1");
    put("cd.bin", &disc("PLAYSTATION", "", ps1, Kept::Raw2));
    put("cd.cue", b"FILE \"cd.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n");
    put("saturn.bin", &disc("SEGA SEGASATURN", "SEGA SEGASATURN MADE UP", ("A.TXT;1", "a"), Kept::Raw1));
    put("saturn.cue", b"FILE \"saturn.bin\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n");
    put("dvd.iso", &disc("PLAYSTATION", "", ("SYSTEM.CNF;1", "BOOT2 = cdrom0:\\MADE_000.01;1"), Kept::Iso));
    let track = disc("SEGA SEGAKATANA", "SEGA SEGAKATANA MADE UP", ("A.TXT;1", "a"), Kept::Raw1);
    for name in ["track01.bin", "track02.raw", "track03.bin"] {
        put(name, &track);
    }
    put("gd.gdi", b"3\n1 0 4 2352 track01.bin 0\n2 756 0 2352 track02.raw 0\n3 45000 4 2352 track03.bin 0\n");
}

#[test]
fn a_chd_goes_by_the_disc_inside_it_not_its_folder() {
    let files = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files");
    let mut wrong = vec![];
    for (name, platform, why) in [
        ("chdman-cd.chd", Some("ps1"), "SYSTEM.CNF"),
        ("chdman-cd-none.chd", Some("ps1"), "SYSTEM.CNF"),
        ("chdman-cd-cdzl.chd", Some("ps1"), "SYSTEM.CNF"),
        ("chdman-saturn.chd", Some("saturn"), "first sector"),
        ("chdman-dvd.chd", Some("ps2"), "SYSTEM.CNF"),
        ("chdman-gd.chd", Some("dreamcast"), "GD-ROM"),
        // Packed a way that isn't read: a disc, and no more.
        ("chdman-cd-cdfl.chd", None, ""),
    ] {
        let path = Some(files.join(name).to_string_lossy().into_owned());
        let asked = UntaggedFile { key: "k".into(), name: name.into(), path, known: vec!["platform:psp".into()] };
        let got = tag_file(&files, &asked);
        let first = got.tags.iter().find(|t| t.tag.starts_with("platform:")).unwrap();
        let expected = format!("platform:{}", platform.unwrap_or("psp"));
        if first.tag != expected || !first.why.contains(why) || got.sure("format") != Some("chd") {
            wrong.push(format!("{name}: {got:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
