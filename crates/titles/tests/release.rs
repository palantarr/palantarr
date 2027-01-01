//! What else a release's name says, held to its corpus.

use palantarr_titles::release;
use serde::Deserialize;

#[derive(Deserialize)]
struct Case {
    name: String,
    input: String,
    group: Option<String>,
    #[serde(default)]
    languages: Vec<String>,
}

#[test]
fn a_release_names_its_group_as_its_case_says() {
    let cases: Vec<Case> = serde_json::from_str(include_str!("release_corpus.json")).unwrap();
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|c| {
            let got = release::group(&c.input);
            (got != c.group).then(|| format!("{}: got {got:?}, want {:?}", c.name, c.group))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_release_names_its_languages_as_its_case_says() {
    let cases: Vec<Case> = serde_json::from_str(include_str!("release_corpus.json")).unwrap();
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|c| {
            let got = release::languages(&c.input);
            (got != c.languages).then(|| format!("{}: got {got:?}, want {:?}", c.name, c.languages))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
