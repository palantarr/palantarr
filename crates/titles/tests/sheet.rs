//! What a disc's sheet names, and which disc of several a name is, held to
//! `sheet_corpus.json`.
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use palantarr_titles::sheet::{disc, named};
use serde::Deserialize;

#[derive(Deserialize)]
struct Corpus {
    sheets: Vec<Sheet>,
    discs: Vec<Disc>,
}

#[derive(Deserialize)]
struct Sheet {
    path: String,
    text: String,
    names: Vec<String>,
}

#[derive(Deserialize)]
struct Disc {
    name: String,
    title: Option<String>,
    disc: Option<u32>,
}

fn corpus() -> Corpus {
    serde_json::from_str(include_str!("sheet_corpus.json")).unwrap()
}

#[test]
fn a_sheet_names_the_files_beside_it() {
    for s in corpus().sheets {
        assert_eq!(named(&s.path, &s.text), s.names, "{}: {}", s.path, s.text);
    }
}

#[test]
fn a_disc_of_several_is_known_by_its_name() {
    for d in corpus().discs {
        assert_eq!(disc(&d.name), d.title.zip(d.disc), "{}", d.name);
    }
}
