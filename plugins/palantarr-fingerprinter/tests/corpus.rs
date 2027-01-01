//! The corpus (`corpus.json`): each case a file, made ([`make`]), and what
//! it's tagged. And bytes that lie or stop short, which say nothing and
//! never panic.
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod make;

use std::collections::BTreeMap;
use std::path::Path;

use make::Make;
use palantarr_plugin_palantarr_fingerprinter::tag_file;
use palantarr_sdk::testing::{Gen, TempDir};
use palantarr_sdk::{TaggedFile, UntaggedFile};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    case: String,
    path: String,
    #[serde(default)]
    make: Make,
    /// Files beside it, or itself, by name: their text, or how they're made.
    #[serde(default)]
    beside: BTreeMap<String, Beside>,
    #[serde(default)]
    known: Vec<String>,
    platform: Option<String>,
    format: Option<String>,
    /// What the platform's reason mentions.
    why: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Beside {
    Text(String),
    Made(Box<Make>),
}

fn cases() -> Vec<Case> {
    serde_json::from_str(include_str!("corpus.json")).unwrap()
}

fn write(at: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(at, bytes).unwrap();
}

fn tagged(root: &Path, at: &Path, known: &[String]) -> TaggedFile {
    let asked = UntaggedFile {
        key: "k".into(),
        name: at.file_name().unwrap().to_string_lossy().into_owned(),
        path: Some(at.to_string_lossy().into_owned()),
        known: known.to_vec(),
    };
    tag_file(root, &asked)
}

#[test]
fn each_file_of_the_corpus_is_tagged_as_it_is() {
    let mut wrong = vec![];
    for c in cases() {
        let dir = TempDir::new("fingerprint");
        let at = dir.path().join("lib").join(&c.path);
        write(&at, &c.make.bytes());
        for (name, holds) in &c.beside {
            let bytes = match holds {
                Beside::Text(t) => t.as_bytes().to_vec(),
                Beside::Made(m) => m.bytes(),
            };
            write(&at.parent().unwrap().join(name), &bytes);
        }
        let got = tagged(dir.path(), &at, &c.known);
        let (platform, format) = (got.sure("platform"), got.sure("format"));
        if (platform, format) != (c.platform.as_deref(), c.format.as_deref()) || got.unread.is_some() {
            wrong.push(format!("{}: {platform:?} {format:?}: {got:?}", c.case));
        }
        let why = got.tags.iter().find(|t| t.tag.starts_with("platform:")).map_or("", |t| t.why.as_str());
        if c.why.as_ref().is_some_and(|w| !why.contains(w.as_str())) {
            wrong.push(format!("{}: why {why:?}, not {:?}", c.case, c.why));
        }
        if got.tags.iter().any(|t| t.confidence > 100 || t.why.is_empty() || t.parts().is_none())
            || !got.tags.is_sorted_by_key(|t| std::cmp::Reverse(t.confidence))
        {
            wrong.push(format!("{}: {:?}", c.case, got.tags));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_file_cut_short_or_scrambled_is_still_answered() {
    let mut pick = Gen(0x5EED);
    let chds = ["chdman-cd.chd", "chdman-dvd.chd"]
        .map(|f| std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files").join(f)).unwrap());
    let made = cases().into_iter().map(|c| (c.path, c.make.bytes()));
    let files: Vec<(String, Vec<u8>)> = made.chain(chds.map(|b| ("game.chd".to_owned(), b))).collect();
    let dir = TempDir::new("fingerprint-lies");
    for (path, bytes) in files.iter().filter(|(_, b)| !b.is_empty()) {
        let at = dir.path().join(path);
        for _ in 0..12 {
            let mut b = bytes[..=pick.below(bytes.len())].to_vec();
            for _ in 0..pick.below(24) {
                // Mostly in its header, where lengths and offsets are.
                let within = if pick.below(3) == 0 { b.len() } else { b.len().min(256) };
                let i = pick.below(within);
                b[i] = pick.next() as u8;
            }
            write(&at, &b);
            tagged(dir.path(), &at, &[]);
        }
    }
}
