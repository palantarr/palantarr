//! A title's extras: held to a corpus of libraries' files, and to what holds
//! whatever the files.

use std::collections::BTreeMap;

use palantarr_sdk::testing::Gen;
use palantarr_titles::extra::{ExtraKind, extras, reads_as_extra};
use serde::Deserialize;

#[derive(Deserialize)]
struct Case {
    name: String,
    /// A library's videos.
    files: Vec<String>,
    /// Those that are extras.
    extras: BTreeMap<String, Its>,
}

#[derive(Debug, PartialEq, Deserialize)]
struct Its {
    kind: ExtraKind,
    of: Vec<String>,
}

#[test]
fn a_librarys_extras_are_what_its_case_says() {
    let cases: Vec<Case> = serde_json::from_str(include_str!("extra_corpus.json")).unwrap();
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|case| {
            let found = extras(&case.files).into_iter().map(|(file, e)| (file, Its { kind: e.kind, of: e.of }));
            let got: BTreeMap<_, _> = found.collect();
            (got != case.extras).then(|| format!("{}: got {got:#?}, want {:#?}", case.name, case.extras))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn an_extra_is_always_of_a_title_that_is_there() {
    const PARTS: &[&str] = &[
        "A Film (1999)",
        "Extras",
        "Sample",
        "sample",
        "Shorts",
        "Season 01",
        "Specials",
        "A Show S01E01",
        "A Show S00E01",
        "A Film (1999)-trailer",
        "trailer",
        "Films",
        "BDMV",
        "-",
        "",
        "ß é.",
    ];
    let mut g = Gen(0x0e47_4a5e);
    for _ in 0..5000 {
        let seed = g.0;
        let path = |g: &mut Gen| {
            let parts: Vec<&str> = (0..1 + g.below(4)).map(|_| g.pick(PARTS)).collect();
            format!("{}{}", parts.join("/"), g.pick(&[".mkv", ".mp4", "/BDMV/index.bdmv", ""]))
        };
        let files: Vec<String> = (0..g.below(7)).map(|_| path(&mut g)).collect();
        let found = extras(&files);
        for (file, extra) in &found {
            assert!(files.contains(file) && !extra.of.is_empty(), "{file:?} of {files:?} (seed {seed:#x})");
            for of in &extra.of {
                assert!(files.contains(of) && !found.contains_key(of), "{file:?} of {of:?} (seed {seed:#x})");
            }
        }
        for file in &files {
            assert!(!found.contains_key(file) || reads_as_extra(file).is_some(), "{file:?} (seed {seed:#x})");
        }
    }
}
