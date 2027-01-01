//! Whose a download is, when more than one title kept has its name: told by
//! what else it says, else a person's to pick.

use std::collections::BTreeMap;
use std::path::Path;

use palantarr_sdk::{Candidate, Download};

use crate::{Fetched, Keeper, Requestable, Shelved, ask_person, release_names};

/// How sure each title a download may be is: as sure as the others.
const EVEN: u8 = 50;

/// What a download says of whose it is, besides its title.
#[derive(Clone, Debug, Default)]
pub struct Says {
    pub external_ids: BTreeMap<String, String>,
    pub year: Option<i32>,
    /// The names it goes by: its release's, its file's, its folders'.
    pub releases: Vec<String>,
}

/// Whose a download is, of the titles kept.
#[derive(Clone, Debug, PartialEq)]
pub enum Whose<'a, T> {
    One(&'a T),
    /// Any of these: nothing it says picks between them.
    Several(Vec<&'a T>),
    NoOne,
}

/// Those of `among` that are `so`, if any is; else all.
fn narrowed<T>(among: Vec<&T>, so: impl Fn(&T) -> bool) -> Vec<&T> {
    let those: Vec<&T> = among.iter().copied().filter(|t| so(t)).collect();
    if those.is_empty() { among } else { those }
}

impl Says {
    /// The one of `kept` a download saying this is for, of those it `is` by
    /// name: the one its release was grabbed for, or came in as (a download
    /// stays while it seeds), else of its ids, else of its year, else the
    /// only one to come. Of several left, those to come, if any is.
    pub fn whose<'a, T: Requestable + Fetched + Shelved>(
        &self,
        kept: &'a [T],
        is: impl Fn(&T) -> bool,
    ) -> Whose<'a, T> {
        let named: Vec<&T> = kept.iter().filter(|t| is(t)).collect();
        let named = narrowed(named, |t| {
            let grabs = t.grabs();
            let came = |r: &String| t.came_as(r) || grabs.grabbed.contains(r) || grabs.imported_name() == Some(r);
            self.releases.iter().any(came)
        });
        let named =
            narrowed(named, |t| palantarr_titles::ids::agree(t.external_ids(), &self.external_ids) == Some(true));
        let named = narrowed(named, |t| self.year.is_some() && t.about().year == self.year);
        let named = if named.len() > 1 { narrowed(named, Shelved::coming) } else { named };
        match named.as_slice() {
            [] => Whose::NoOne,
            [one] => Whose::One(one),
            _ => Whose::Several(named),
        }
    }
}

/// The names finished download `d`, whose file is `file`, goes by.
pub fn names_of(d: &Download, file: &Path) -> Vec<String> {
    release_names(d).map(str::to_owned).chain([palantarr_titles::disc::file_name(file)]).collect()
}

/// The one of `kept` a person picked as `picked`, of those it `is` by name:
/// of its ids first, then of exactly its year (or, like it, of none).
pub fn picked_among<'a, T: Requestable>(kept: &'a [T], picked: &Candidate, is: impl Fn(&T) -> bool) -> Option<&'a T> {
    let named = narrowed(kept.iter().filter(|t| is(t)).collect(), |t| {
        palantarr_titles::ids::agree(t.external_ids(), &picked.external_ids) == Some(true)
    });
    narrowed(named, |t| t.about().year == picked.year).first().copied()
}

/// `several`, as a person is asked: "Kestrel (1998) or Kestrel (2011)".
pub fn any_of<T: Requestable>(several: &[&T]) -> String {
    let named = |t: &&T| match t.about().year {
        Some(y) => format!("{} ({y})", t.about().title),
        None => t.about().title.clone(),
    };
    let named: Vec<String> = several.iter().map(named).collect();
    format!("it may be {}", named.join(" or "))
}

/// Whether `file`, which may be any of `several` of `keeper`'s titles,
/// waits for a person to pick ([`ask_person`]). When nobody takes it, it's
/// left where it is, and its history says why.
pub async fn ask_which<K: Keeper>(keeper: &K, file: &Path, several: &[&K::Title]) -> bool {
    let Some(first) = several.first() else { return false };
    let candidates = several.iter().map(|t| Candidate { confidence: EVEN, ..K::candidate(t) }).collect();
    let (title, asks) = (&first.about().title, any_of(several));
    if ask_person(K::ID, title, file, candidates, &asks, keeper.history()).await {
        return true;
    }
    keeper.history().record_failure(title, format!("Not imported: {}: {asks}", file.display())).await;
    false
}
