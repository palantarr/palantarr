//! Which files are one game, held to `set_corpus.json`.
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use palantarr_plugin_palantarr_games::sets::{File, Member, Set, of};
use serde::Deserialize;

#[derive(Deserialize)]
struct Case {
    case: String,
    files: Vec<Listed>,
    sets: Vec<Wanted>,
}

/// A file: its path, or that and what else is known of it.
#[derive(Deserialize)]
#[serde(untagged)]
enum Listed {
    Path(String),
    Known {
        path: String,
        #[serde(default)]
        names: Vec<String>,
        called: Option<String>,
        owner: Option<String>,
        /// Null for one that's no game by itself; else its folder's.
        #[serde(default = "folders")]
        platform: Option<String>,
    },
}

fn folders() -> Option<String> {
    Some(String::new())
}

#[derive(Deserialize)]
struct Wanted {
    title: String,
    editions: Vec<Vec<String>>,
    #[serde(default)]
    extras: Vec<String>,
}

fn file(listed: &Listed) -> File {
    let at = |path: &str, called: Option<&str>| {
        let root = path.split('/').next().unwrap().to_owned();
        (File::at(path, &root, called, &[]), root)
    };
    match listed {
        Listed::Path(path) => {
            let (mut file, root) = at(path, None);
            file.platform = Some(root);
            file
        }
        Listed::Known { path, names, called, owner, platform } => {
            let (mut file, root) = at(path, called.as_deref());
            file.platform = platform.is_some().then_some(root);
            (file.names, file.owner) = (names.clone(), owner.clone());
            file
        }
    }
}

fn said(members: &[Member]) -> Vec<String> {
    members.iter().map(|(path, kind)| kind.map_or_else(|| path.clone(), |k| format!("{k}:{path}"))).collect()
}

#[test]
fn files_are_put_together_by_the_game_they_are() {
    let cases: Vec<Case> = serde_json::from_str(include_str!("set_corpus.json")).unwrap();
    let mut wrong = vec![];
    for c in cases {
        let got = of(&c.files.iter().map(file).collect::<Vec<_>>());
        let got: Vec<_> = got
            .iter()
            .map(|s: &Set| (s.title.clone(), s.editions.iter().map(|e| said(e)).collect::<Vec<_>>(), said(&s.extras)))
            .collect();
        let wanted: Vec<_> = c.sets.into_iter().map(|s| (s.title, s.editions, s.extras)).collect();
        if got != wanted {
            wrong.push(format!("{}:\n  got    {got:?}\n  wanted {wanted:?}", c.case));
        }
    }
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
}

#[derive(Deserialize)]
struct Added {
    why: String,
    path: String,
    /// Each its title and its file.
    games: Vec<(String, String)>,
    kind: Option<String>,
    to: Vec<usize>,
    whole: bool,
}

#[test]
fn each_file_adds_to_the_game_expected() {
    let cases: Vec<Added> = serde_json::from_str(include_str!("adds_corpus.json")).unwrap();
    for case in cases {
        let games: Vec<(&str, &str)> = case.games.iter().map(|(t, f)| (t.as_str(), f.as_str())).collect();
        let got = palantarr_plugin_palantarr_games::sets::adds_to(&case.path, &games);
        let got = got.map_or((None, vec![], false), |a| (Some(a.kind.to_owned()), a.to, a.whole));
        assert_eq!(got, (case.kind, case.to, case.whole), "{}", case.why);
    }
}
