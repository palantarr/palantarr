//! What a file's first bytes say it is, as the extensions it may carry
//! (`kinds.json`): the real files beside this, and heads written out.
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use palantarr_probe::{
    HEAD, kinds,
    testing::{In, real},
};
use serde::Deserialize;

#[derive(Deserialize)]
struct Case {
    case: String,
    file: Option<String>,
    hex: Option<String>,
    kinds: Vec<String>,
}

fn bytes(hex: &str) -> Vec<u8> {
    (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect()
}

#[test]
fn a_files_first_bytes_say_the_extensions_it_may_carry() {
    let cases: Vec<Case> = serde_json::from_str(include_str!("kinds.json")).unwrap();
    for c in cases {
        let said = match (&c.file, &c.hex) {
            (Some(f), _) => {
                let bytes = std::fs::read(real(f)).unwrap();
                kinds(&bytes[..HEAD.min(bytes.len())])
            }
            (None, Some(h)) => kinds(&bytes(h)),
            (None, None) => panic!("{}: a file or its bytes", c.case),
        };
        assert_eq!(said, c.kinds, "{}", c.case);
    }
}

#[test]
fn an_epub_is_a_zip_whose_first_entry_says_so() {
    let epub = palantarr_probe::testing::zip(&[
        In("mimetype", b"application/epub+zip", false),
        In("OEBPS/content.opf", b"<package/>", true),
    ]);
    assert_eq!(kinds(&epub[..HEAD.min(epub.len())]), ["epub"]);
    let comic = palantarr_probe::testing::zip(&[In("001.jpg", b"\xff\xd8\xff", false)]);
    assert_eq!(kinds(&comic[..HEAD.min(comic.len())]), ["zip", "cbz"]);
}
