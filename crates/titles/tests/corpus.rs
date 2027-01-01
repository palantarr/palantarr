//! The parsers held to their corpora: real release and file names, each
//! with what it says.

use std::collections::BTreeMap;

use palantarr_titles::{
    comic,
    episode::{self, EpisodeMatch},
    film, quality, release,
};
use serde::Deserialize;

#[derive(Deserialize)]
struct FilmCase {
    name: String,
    input: String,
    title: String,
    year: Option<i32>,
    edition: Option<String>,
    quality_label: String,
    codec: Option<String>,
    #[serde(default)]
    external_ids: BTreeMap<String, String>,
}

#[test]
fn a_films_name_says_what_its_case_says() {
    let cases: Vec<FilmCase> = serde_json::from_str(include_str!("film_corpus.json")).unwrap();
    assert!(cases.len() >= 10);
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|case| {
            let p = film::parse(&case.input);
            let got = (&p.title, p.year, &p.edition, p.quality.label(), &p.quality.codec, &p.external_ids);
            let want =
                (&case.title, case.year, &case.edition, case.quality_label.clone(), &case.codec, &case.external_ids);
            (got != want).then(|| format!("{}: got {got:?}, want {want:?}", case.name))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A file's name and what its headers say of its video: the quality they
/// make together ([`quality::ParsedQuality::seen`]).
#[derive(Deserialize)]
struct SeenCase {
    name: String,
    input: String,
    codec: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    quality_label: String,
    quality_codec: Option<String>,
}

#[test]
fn a_files_headers_say_its_quality_over_its_name() {
    let cases: Vec<SeenCase> = serde_json::from_str(include_str!("seen_corpus.json")).unwrap();
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|case| {
            let q = quality::parse_quality(&case.input).seen(case.codec.as_deref(), case.width.zip(case.height));
            let got = (q.label(), q.codec);
            let want = (case.quality_label.clone(), case.quality_codec.clone());
            (got != want).then(|| format!("{}: got {got:?}, want {want:?}", case.name))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[derive(Deserialize)]
struct EpisodeCase {
    name: String,
    filename: String,
    series_title: String,
    year: Option<i32>,
    episode_match: Option<EpisodeMatch>,
    episode_title: Option<String>,
    quality_label: String,
    codec: Option<String>,
    proper: bool,
    repack: bool,
    #[serde(default)]
    external_ids: BTreeMap<String, String>,
    /// The languages its name tags ([`release::languages`]), where the case
    /// says.
    languages: Option<Vec<String>>,
}

#[test]
fn an_episodes_name_says_what_its_case_says() {
    let cases: Vec<EpisodeCase> = serde_json::from_str(include_str!("episode_corpus.json")).unwrap();
    assert!(cases.len() >= 10);
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|case| {
            let p = episode::parse(&case.filename);
            let q = &p.quality;
            let got = (
                (&p.series_title, p.year, &p.episode_match, &p.episode_title),
                (q.label(), &q.codec, q.proper, q.repack),
            );
            let want = (
                (&case.series_title, case.year, &case.episode_match, &case.episode_title),
                (case.quality_label.clone(), &case.codec, case.proper, case.repack),
            );
            let ids_wrong = case.external_ids.iter().any(|(k, v)| p.external_ids.get(k) != Some(v));
            let languages = release::languages(&case.filename);
            let languages_wrong = case.languages.as_ref().is_some_and(|want| languages != *want);
            (got != want || ids_wrong || languages_wrong).then(|| {
                let ids = &p.external_ids;
                format!("{}: got {got:?} {ids:?} {languages:?}, want {want:?} {:?}", case.name, case.languages)
            })
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_series_folder_says_its_title_year_and_ids() {
    let f = episode::parse_series_folder("The Expanse (2015) {tvdb-280619} [tmdb-63639] (imdb-tt3230854)");
    assert_eq!((f.title.as_str(), f.year), ("The Expanse", Some(2015)));
    assert_eq!(f.external_ids.get("tvdb").map(String::as_str), Some("280619"));
    assert_eq!(f.external_ids.get("tmdb").map(String::as_str), Some("63639"));
    assert_eq!(f.external_ids.get("imdb").map(String::as_str), Some("tt3230854"));
}

#[derive(Deserialize)]
struct PathCase {
    name: String,
    input: String,
    says_nothing: bool,
    #[serde(default)]
    library_folder: bool,
    season_folder: Option<u32>,
    bare_episode: Option<u32>,
}

/// A path's parts: whether one names a title, a season or an episode.
#[test]
fn a_path_part_says_what_its_case_says() {
    let cases: Vec<PathCase> = serde_json::from_str(include_str!("path_corpus.json")).unwrap();
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|case| {
            let stem = case.input.rsplit_once('.').filter(|(_, e)| e == &"mkv").map_or(case.input.as_str(), |s| s.0);
            let got = (
                palantarr_titles::says_nothing(stem),
                palantarr_titles::is_library_folder(&case.input),
                episode::season_folder(&case.input),
                episode::bare_episode(&case.input),
            );
            let want = (case.says_nothing, case.library_folder, case.season_folder, case.bare_episode);
            (got != want).then(|| format!("{}: got {got:?}, want {want:?}", case.name))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[derive(Deserialize)]
struct ComicCase {
    name: String,
    input: String,
    series: String,
    volume: Option<u32>,
    number: Option<String>,
    year: Option<i32>,
    #[serde(default)]
    external_ids: BTreeMap<String, String>,
}

#[test]
fn a_comics_name_says_what_its_case_says() {
    let cases: Vec<ComicCase> = serde_json::from_str(include_str!("comic_corpus.json")).unwrap();
    assert!(cases.len() >= 10);
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|case| {
            let p = comic::parse(&case.input);
            let got = (&p.series, p.volume, &p.number, p.year, &p.external_ids);
            let want = (&case.series, case.volume, &case.number, case.year, &case.external_ids);
            (got != want).then(|| format!("{}: got {got:?}, want {want:?}", case.name))
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "{}",
        wrong.join(
            "
"
        )
    );
}
