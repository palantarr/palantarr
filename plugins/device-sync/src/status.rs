//! What the page shows: each folder, the files being placed with their
//! step and bytes, and what waits and why.

use std::collections::BTreeMap;

use palantarr_file_ops::folder::Opened;
use palantarr_sdk::{
    JobOutcome,
    runtime::{Host, PluginError},
};
use serde::{Deserialize, Serialize};

use crate::{
    config::{Shared, Target},
    folder::{MARKER, Recycled, answers},
    pass,
    record::{Record, Records, Step},
    shared::{
        entry::{Offer, Seen},
        unsent,
    },
};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    /// Whom the folders are kept in step for: no one yet, until asked.
    pub whom_for: Option<String>,
    /// Why nothing was done at all, last time.
    pub error: Option<String>,
    pub folders: Vec<FolderStatus>,
    /// The folders of the user's own files.
    #[serde(default)]
    pub shared: Vec<SharedStatus>,
    /// Kept files with no place in any folder, and why.
    pub unplaced: Vec<Left>,
    /// Whether there's more to do that needs no one.
    pub more: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderStatus {
    pub media_type: String,
    pub folder: String,
    /// Why it isn't kept in step.
    pub error: Option<String>,
    /// How many files are placed, and their bytes.
    pub placed: usize,
    pub placed_bytes: u64,
    /// What the copies replaced since hold, until the user deletes them.
    pub recycled_bytes: u64,
    /// Whether some of that couldn't be read: it's that much at least.
    #[serde(default)]
    pub recycled_unread: bool,
    /// The files that aren't settled.
    pub files: Vec<FileStatus>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileStatus {
    pub title: String,
    pub path: String,
    /// What's being done, in words; none, nothing is.
    pub step: Option<String>,
    pub done_bytes: u64,
    pub total_bytes: u64,
    /// Why it waits.
    pub why: Option<String>,
}

/// A folder of the user's own files, on this device.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedStatus {
    pub name: String,
    pub folder: String,
    /// Why it isn't kept in step.
    pub error: Option<String>,
    /// Whether its files were in it and it's empty now, or another: it's
    /// synced again once it's back, or the user has it started again.
    pub emptied: bool,
    /// How many files are the same here and stored.
    pub in_step: usize,
    /// How many aren't stored as they are on the disk now: the next pass
    /// sends them.
    #[serde(default)]
    pub unsent: usize,
    pub recycled_bytes: u64,
    #[serde(default)]
    pub recycled_unread: bool,
    pub waiting: Vec<SharedFile>,
}

/// A shared file that isn't in step.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedFile {
    pub path: String,
    pub why: String,
    /// What the user may choose; none, it goes on by itself or can't.
    pub offers: Vec<Offer>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Left {
    pub name: String,
    pub why: String,
}

/// How `targets`' folders and the `shared` ones stand.
pub async fn of(host: &Host, targets: &[Target], shared: &[Shared]) -> Result<Status, PluginError> {
    let last = pass::last(host).await?;
    let records: Vec<Record> =
        Records::new(host.clone()).all::<Record>().await?.into_iter().map(|h| h.record).collect();
    let mut silent = BTreeMap::new();
    for folder in targets.iter().map(|t| &t.folder).chain(shared.iter().map(|s| &s.folder)) {
        if !silent.contains_key(folder) {
            silent.insert(folder, answers(folder).await.err());
        }
    }
    // What's known without it is said all the same.
    let why = |folder: &String| silent.get(folder).cloned().flatten();
    let held = |folder: &String| if why(folder).is_some() { Recycled::default() } else { Recycled::of(folder) };
    let folder = |t: &Target| {
        let theirs = || records.iter().filter(|r| r.folder == t.folder && r.media_type == t.media_type);
        let placed: Vec<u64> = theirs().filter_map(|r| r.placed.as_ref()).map(|p| p.size).collect();
        let recycled = held(&t.folder);
        FolderStatus {
            media_type: t.media_type.clone(),
            folder: t.folder.clone(),
            error: why(&t.folder).or_else(|| last.folders.get(&t.folder).cloned()),
            placed: placed.len(),
            placed_bytes: placed.iter().sum(),
            recycled_bytes: recycled.bytes,
            recycled_unread: recycled.unread,
            files: theirs().filter(|r| r.work.is_some() || r.waits.is_some()).map(file).collect(),
        }
    };
    let seen: Vec<Seen> = Records::new(host.clone()).all().await?.into_iter().map(|h| h.record).collect();
    let own = |s: &Shared| {
        let theirs = || seen.iter().filter(|r| r.folder == s.folder && r.name == s.name);
        let waits = |r: &Seen| {
            let waits = r.waits.clone()?;
            Some(SharedFile { path: r.path.clone(), why: waits.why, offers: waits.offers })
        };
        let there = why(&s.folder).is_none();
        let recycled = held(&s.folder);
        SharedStatus {
            name: s.name.clone(),
            folder: s.folder.clone(),
            error: why(&s.folder).or_else(|| last.shared.get(&s.name).cloned()),
            emptied: there && theirs().any(|r| r.agreed.is_some()) && !Opened::is_claimed(&s.folder, MARKER),
            in_step: theirs().filter(|r| r.agreed.is_some() && r.waits.is_none()).count(),
            unsent: if there { unsent(s, &theirs().collect::<Vec<_>>()) } else { 0 },
            recycled_bytes: recycled.bytes,
            recycled_unread: recycled.unread,
            waiting: theirs().filter_map(waits).collect(),
        }
    };
    // Entries of one folder and media type are one folder's files.
    let mut each: Vec<&Target> = vec![];
    for t in targets {
        if !each.iter().any(|e| (&e.folder, &e.media_type) == (&t.folder, &t.media_type)) {
            each.push(t);
        }
    }
    let left = |(name, why): (String, String)| Left { name, why };
    Ok(Status {
        folders: each.into_iter().map(folder).collect(),
        shared: shared.iter().map(own).collect(),
        whom_for: host.whom_for().await?.map(|f| f.name),
        error: last.error,
        unplaced: last.unplaced.into_iter().map(left).collect(),
        more: last.more,
    })
}

fn file(r: &Record) -> FileStatus {
    let mut shown = FileStatus {
        title: r.title.clone(),
        path: r.path.clone(),
        why: r.waits.as_ref().map(|w| w.why.clone()),
        ..FileStatus::default()
    };
    if let Some(work) = &r.work {
        let (step, of) = match (work.step, &work.version) {
            (Step::Comparing, None) => ("Checking it's unchanged, to take it away", work.size),
            (Step::Comparing, Some(_)) => {
                ("Checking the one there is unchanged", r.placed.as_ref().map_or(work.size, |p| p.size))
            }
            (Step::Fetching, _) => ("Copying", work.size),
            (Step::Checking, _) => ("Checking the copy", work.size),
            (Step::Placing, _) => ("Putting it in place", work.size),
        };
        let done = if work.step == Step::Placing { of } else { work.done };
        (shown.step, shown.done_bytes, shown.total_bytes) = (Some(step.into()), done, of);
    }
    shown
}

impl Status {
    /// The job's own word on it.
    pub fn outcome(&self) -> JobOutcome {
        let titles = self.folders.iter().map(|f| (&f.folder, &f.error));
        let of = titles.chain(self.shared.iter().map(|s| (&s.name, &s.error)));
        let refused: Vec<String> = of.filter_map(|(f, e)| Some(format!("{f}: {}", e.as_ref()?))).collect();
        let sum = |of: fn(&FolderStatus) -> usize| self.folders.iter().map(of).sum::<usize>();
        let waiting = sum(|f| f.files.iter().filter(|f| f.why.is_some()).count()) + self.unplaced.len();
        let mut said = format!("{} files placed, {waiting} waiting", sum(|f| f.placed));
        if !self.shared.is_empty() {
            let of = |count: fn(&SharedStatus) -> usize| self.shared.iter().map(count).sum::<usize>();
            said += &format!("; {} of your own in step, {} waiting", of(|s| s.in_step), of(|s| s.waiting.len()));
        }
        match refused.is_empty() {
            true => JobOutcome::ok(said),
            false => JobOutcome::failed(format!("{}; {said}", refused.join("; "))),
        }
    }
}
