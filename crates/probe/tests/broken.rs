//! What of a file's own structure says it can't be whole (`broken.json`):
//! real files cut, blanked or patched, and heads written out.
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use std::io::Cursor;

use palantarr_probe::{Broken, broken, broken_head, broken_reader, testing::real};
use serde::Deserialize;

/// Hex as bytes, spaces aside.
fn bytes(hex: &str) -> Vec<u8> {
    let hex: String = hex.split_whitespace().collect();
    (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect()
}

/// The bytes of `file`, or those of `hex`, changed as the rest says, in
/// their order here.
#[derive(Deserialize)]
struct Case {
    case: String,
    #[serde(default)]
    file: Option<String>,
    #[serde(default)]
    hex: String,
    /// Bytes put at a place.
    #[serde(default)]
    set: Vec<(usize, String)>,
    #[serde(default)]
    zero: Option<(usize, usize)>,
    #[serde(default)]
    drop: Option<(usize, usize)>,
    /// How many are kept.
    #[serde(default)]
    keep: Option<usize>,
    #[serde(default)]
    more: String,
    broken: Option<Broken>,
}

impl Case {
    fn made(&self) -> Vec<u8> {
        let mut made = self.file.as_ref().map_or_else(|| bytes(&self.hex), |f| std::fs::read(real(f)).unwrap());
        for (at, hex) in &self.set {
            let put = bytes(hex);
            made[*at..*at + put.len()].copy_from_slice(&put);
        }
        if let Some((from, to)) = self.zero {
            made[from..to].fill(0);
        }
        if let Some((from, to)) = self.drop {
            made.drain(from..to);
        }
        made.truncate(self.keep.unwrap_or(usize::MAX));
        made.extend(bytes(&self.more));
        made
    }
}

#[test]
fn a_file_its_own_structure_says_isnt_whole_is_broken_and_no_other() {
    let cases: Vec<Case> = serde_json::from_str(include_str!("broken.json")).unwrap();
    for c in cases {
        let made = c.made();
        let said = broken_reader(&mut Cursor::new(&made), made.len() as u64).unwrap();
        assert_eq!(said, c.broken, "{}", c.case);
    }
}

#[test]
fn every_whole_file_is_let_be() {
    for file in std::fs::read_dir(real("")).unwrap() {
        let path = file.unwrap().path();
        // One of the fuzzer's is a real file cut short.
        let cut = path.ends_with("fuzz-crash-1.mp4").then_some(Broken::CutShort);
        assert_eq!(broken(&path).unwrap(), cut, "{}", path.display());
    }
}

#[test]
fn a_volume_of_several_is_not_judged_by_itself() {
    let dir = std::env::temp_dir().join(format!("palantarr-broken-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cut = &std::fs::read(real("comic.cb7")).unwrap()[..380];
    let at = |name: &str| {
        std::fs::write(dir.join(name), cut).unwrap();
        broken(&dir.join(name)).unwrap()
    };
    let said = (at("a.7z.001"), at("a.7z"));
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(said, (None, Some(Broken::CutShort)));
}

#[test]
fn a_head_says_what_it_can_without_the_rest() {
    let cases: Vec<Case> = serde_json::from_str(include_str!("broken.json")).unwrap();
    for c in cases.iter().filter(|c| c.case.contains("CHD")) {
        let made = c.made();
        assert_eq!(broken_head(&made, Some(made.len() as u64)), c.broken, "{}", c.case);
    }
    let past = cases.iter().find(|c| c.broken == Some(Broken::CutShort) && c.case.contains("CHD")).unwrap();
    assert_eq!(broken_head(&past.made(), None), None, "its size not known");
}
