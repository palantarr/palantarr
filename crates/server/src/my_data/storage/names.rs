//! What copies are called, and which are kept: the name says when a copy
//! was made and by which link, so any server finds them again and none
//! removes another's.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, NaiveDateTime, Utc};
use palantarr_api::own_storage::{CopyForm, KeptCopy};

use crate::my_data::format::CONTENTS;

const START: &str = "my-data-";
const STAMP: &str = "%Y%m%dT%H%M%SZ";
const ZIP: &str = ".zip";

/// The file a link is tried with, removed again.
pub fn trial(id: &str) -> String {
    format!("palantarr-check-{id}.txt")
}

pub fn name(at: DateTime<Utc>, id: &str, form: CopyForm) -> String {
    let ending = if form == CopyForm::Zip { ZIP } else { "" };
    format!("{START}{}-{id}{ending}", at.format(STAMP))
}

/// The copy `name` is, and the link that made it, if it's one's name.
pub fn read(name: &str) -> Option<(KeptCopy, &str)> {
    let (rest, form) = match name.strip_suffix(ZIP) {
        Some(rest) => (rest, CopyForm::Zip),
        None => (name, CopyForm::Files),
    };
    let (stamp, id) = rest.strip_prefix(START)?.split_once('-')?;
    let made_at = NaiveDateTime::parse_from_str(stamp, STAMP).ok()?.and_utc();
    let own = !id.is_empty() && id.bytes().all(|b| b.is_ascii_hexdigit());
    own.then(|| (KeptCopy { name: name.to_owned(), made_at, form, ours: false }, id))
}

/// The copies among `files` (the paths two parts down), whole or not: a
/// folder is whole once it has the file that's written last.
#[derive(Debug, Default)]
pub struct There {
    /// The newest first.
    pub whole: Vec<KeptCopy>,
    /// Cut short, of this link's own.
    pub begun: Vec<String>,
    /// When the last of its own was, whole or not.
    pub last: Option<DateTime<Utc>>,
}

pub fn there<'a>(files: impl Iterator<Item = &'a str>, id: &str) -> There {
    let mut found: BTreeMap<String, (KeptCopy, bool, bool)> = BTreeMap::new();
    for path in files {
        let (top, rest) = path.split_once('/').map_or((path, None), |(top, rest)| (top, Some(rest)));
        let Some((copy, by)) = read(top) else { continue };
        if (copy.form == CopyForm::Zip) != rest.is_none() {
            continue;
        }
        let ours = by == id;
        let one = found.entry(top.to_owned()).or_insert((KeptCopy { ours, ..copy }, ours, false));
        one.2 |= rest.is_none_or(|r| r == CONTENTS);
    }
    let mut all = There::default();
    for (name, (copy, ours, whole)) in found {
        all.last = all.last.max(ours.then_some(copy.made_at));
        match (whole, ours) {
            (true, _) => all.whole.push(copy),
            (false, true) => all.begun.push(name),
            (false, false) => {}
        }
    }
    all.whole.sort_by(|a, b| (b.made_at, &b.name).cmp(&(a.made_at, &a.name)));
    all
}

/// The link's own copies in `whole` (the newest first) that go: all but the
/// last of each day, of the last `keep` days with one.
pub fn past(whole: &[KeptCopy], keep: u32) -> Vec<String> {
    let mut days = BTreeSet::new();
    let goes = |c: &&KeptCopy| {
        let first = days.insert(c.made_at.date_naive());
        !(first && days.len() <= keep.max(1) as usize)
    };
    whole.iter().filter(|c| c.ours).filter(goes).map(|c| c.name.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_is_found_again_by_its_name_and_whole_once_its_last_file_is_there() {
        let at = "2027-03-04T05:06:07Z".parse().unwrap();
        assert_eq!(name(at, "ab12", CopyForm::Files), "my-data-20270304T050607Z-ab12");
        let zip = name(at, "ff00", CopyForm::Zip);
        assert_eq!(read(&zip).map(|(c, id)| (c.made_at, c.form, id)), Some((at, CopyForm::Zip, "ff00")));
        for not in
            ["my-data-2027.zip", "my-data-20270304T050607Z-", "my-data-20270304T050607Z-a/b", "notes", "my-data-x-ab"]
        {
            assert!(read(not).is_none(), "{not}");
        }
        let files = [
            "my-data-20270304T050607Z-ab12/palantarr.json",
            "my-data-20270304T050607Z-ab12/README.txt",
            "my-data-20270305T050607Z-ab12/README.txt",
            "my-data-20270305T050607Z-ff00/README.txt",
            "my-data-20270306T050607Z-ff00.zip",
            "my-data-20270306T050607Z-ff00/x",
            "holiday/palantarr.json",
        ];
        let found = there(files.into_iter(), "ab12");
        let names: Vec<_> = found.whole.iter().map(|c| (c.name.as_str(), c.ours)).collect();
        assert_eq!(names, [("my-data-20270306T050607Z-ff00.zip", false), ("my-data-20270304T050607Z-ab12", true)]);
        assert_eq!(found.begun, ["my-data-20270305T050607Z-ab12"], "another link's is left alone");
    }

    #[test]
    fn the_last_copy_of_each_of_the_last_days_is_kept_and_no_other_links_touched() {
        let copy = |at: &str, id: &str| name(at.parse().unwrap(), id, CopyForm::Files);
        let names = [
            copy("2027-03-04T01:00:00Z", "aa"),
            copy("2027-03-04T09:00:00Z", "aa"),
            copy("2027-03-05T09:00:00Z", "aa"),
            copy("2027-03-01T09:00:00Z", "aa"),
            copy("2027-03-01T09:00:00Z", "bb"),
        ];
        let files: Vec<String> = names.iter().map(|n| format!("{n}/palantarr.json")).collect();
        let whole = there(files.iter().map(String::as_str), "aa").whole;
        assert_eq!(past(&whole, 2), [names[0].clone(), names[3].clone()]);
        assert_eq!(past(&whole, 9), [names[0].clone()]);
        assert_eq!(past(&whole, 0).len(), 3, "the last always stays");
    }
}
