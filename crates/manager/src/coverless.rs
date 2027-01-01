//! Covers for the titles of a library that have none, which nobody asked
//! for: a file only ever scanned. After a scan the artwork sources are asked
//! for each ([`ask`]), one at a time and at most [`PER_SCAN`] a scan, naming
//! the title so a source may take one from its file. Whether one was found
//! or not is remembered with the file ([`FileRecord`]): it's asked about
//! again once the file changes, its title goes by other ids, or there's
//! another source, and [`TRIES`] times at most where a source failed. A
//! cover a source took from the title's file ([`Taken`]) is none to the
//! sources with art made for it: they're asked again on the same terms.

use std::collections::{BTreeMap, HashSet, VecDeque};

use palantarr_sdk::runtime::{HostError, PluginError, instance_id};
use palantarr_sdk::{FromPlugin, Item, ItemFile, ItemRef, service};
use serde::{Deserialize, Serialize};

use crate::art::{self, FromFile, Place, Titled, Wanted};
use crate::file_tags::{self, FileRecord};
use crate::taken::Taken;
use crate::{Collection, assets, off_runtime, path, served};

/// How many titles one scan asks about.
pub const PER_SCAN: usize = 50;
/// How many scans ask about a title a source failed for.
pub const TRIES: u32 = 3;

/// A title with a file, whose cover is asked for if it has none, or one
/// taken from that.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Coverless {
    pub id: String,
    pub title: String,
    pub external_ids: BTreeMap<String, String>,
    /// Its file, relative to the library: what's remembered goes with it.
    pub file: String,
    /// The folder of the library its cover goes in, and its names there.
    pub dir: String,
    pub wanted: Wanted,
    /// Its cover, relative to the library, if there's one.
    pub art: Option<String>,
}

/// How a title was asked about, kept with its file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asked {
    /// The sources there were to ask.
    pub sources: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_ids: BTreeMap<String, String>,
    /// How many times a source failed, in a row.
    #[serde(default)]
    pub failed: u32,
    /// Its folder couldn't be written in, so nobody was asked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unwritable: bool,
    /// The covers there that were taken from files: the title's, and those
    /// kept with files now gone ([`taken`](crate::taken)).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub taken: Vec<Taken>,
}

impl Asked {
    /// It, for the same file, which `changed` or not: the title is then
    /// asked about anew.
    pub(crate) fn of_file(self, changed: bool) -> Option<Self> {
        match changed {
            false => Some(self),
            true => (!self.taken.is_empty()).then(|| Asked { taken: self.taken, ..Default::default() }),
        }
    }

    /// Whether `sources` or `ids` are others than were asked, or asked by.
    fn news(&self, sources: &[String], ids: &BTreeMap<String, String>) -> bool {
        self.external_ids != *ids || sources.iter().any(|s| !self.sources.contains(s))
    }

    /// Whether asking `sources` by `ids` now would ask something new, or
    /// one that failed again, or anything for a folder that couldn't be
    /// written in.
    fn stale(&self, sources: &[String], ids: &BTreeMap<String, String>) -> bool {
        self.unwritable || (1..TRIES).contains(&self.failed) || self.news(sources, ids)
    }
}

/// How many covers a scan found, and how many titles are left to ask about
/// by the next scans.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Covers {
    pub found: usize,
    pub waiting: usize,
}

impl Covers {
    /// It, as a scan's job says it; none when there's nothing to.
    pub fn said(&self) -> Option<String> {
        let found = (self.found > 0).then(|| format!("{} cover(s) found.", self.found));
        let waiting = (self.waiting > 0)
            .then(|| format!("{} title(s) still to find a cover for, by the next scans.", self.waiting));
        let said: Vec<String> = found.into_iter().chain(waiting).collect();
        (!said.is_empty()).then(|| said.join(" "))
    }
}

/// What came of asking about a title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub id: String,
    pub title: String,
    /// Its cover, relative to the library, if there's one now.
    pub art: Option<String>,
    /// What stopped one being had, and why: its manager's to say.
    pub problems: Vec<String>,
}

/// The titles a scan asks about, one at a time ([`Self::next`]).
pub struct Covering {
    plugin: String,
    media_type: String,
    library_root: String,
    sources: Vec<String>,
    /// The library's covers taken from files.
    taken: Vec<Taken>,
    left: VecDeque<Coverless>,
    of: usize,
    covers: Covers,
}

/// Those of `titles`, the manager `plugin`'s (its declared id) under
/// `library_root`, to be asked about now: with no cover, or one taken from a
/// file ([`Taken`]), whose files are kept ([`FileRecord`]) and weren't asked
/// about as they are. None when there's no source to ask, or none is
/// approved.
pub async fn ask(
    plugin: &str,
    media_type: &str,
    library_root: &str,
    titles: Vec<Coverless>,
) -> Result<Covering, PluginError> {
    let mut covering = Covering {
        plugin: instance_id(plugin),
        media_type: media_type.to_owned(),
        library_root: library_root.to_owned(),
        sources: vec![],
        taken: vec![],
        left: VecDeque::new(),
        of: 0,
        covers: Covers::default(),
    };
    if titles.is_empty() {
        return Ok(covering);
    }
    covering.sources = match served()?.providers(service::ARTWORK, Some(media_type)).await {
        Ok(sources) => sources,
        Err(HostError::PermissionDenied { .. }) => vec![],
        Err(e) => return Err(PluginError::Upstream(format!("which artwork sources there are isn't known: {e}"))),
    };
    if covering.sources.is_empty() {
        return Ok(covering);
    }
    let kept = file_tags::library_tags().await?;
    covering.taken = kept.values().filter_map(|r| r.cover_asked.as_ref()).flat_map(|a| a.taken.clone()).collect();
    let ours: HashSet<&str> = covering.taken.iter().map(|t| t.path.as_str()).collect();
    let lacking = titles.into_iter().filter(|t| t.art.as_deref().is_none_or(|art| ours.contains(art)));
    let (lacking, outdone) = outdone(library_root, lacking.collect()).await?;
    let fresh = |t: &Coverless| {
        let asked = kept.get(&t.file).map(|r| r.cover_asked.as_ref());
        asked.is_some_and(|a| outdone.contains(&t.id) || a.is_none_or(|a| a.stale(&covering.sources, &t.external_ids)))
    };
    let mut left: Vec<Coverless> = lacking.into_iter().filter(fresh).collect();
    // Last, so that they never keep the others waiting.
    left.sort_by_key(|t| kept.get(&t.file).and_then(|r| r.cover_asked.as_ref()).is_some_and(|a| a.unwritable));
    covering.covers.waiting = left.len().saturating_sub(PER_SCAN);
    left.truncate(PER_SCAN);
    covering.of = left.len();
    covering.left = left.into();
    Ok(covering)
}

/// `lacking`, and the ids of those whose cover, taken from a file, has
/// another picture beside it: someone's, which it gives way to.
async fn outdone(
    library_root: &str,
    lacking: Vec<Coverless>,
) -> Result<(Vec<Coverless>, HashSet<String>), PluginError> {
    let root = library_root.to_owned();
    off_runtime(move || {
        let taken = lacking.iter().filter(|t| t.art.is_some());
        let outdone = taken.filter(|t| art::several(&root, &t.dir, &t.wanted)).map(|t| t.id.clone()).collect();
        (lacking, outdone)
    })
    .await
}

impl Covering {
    /// What came of it so far.
    pub fn covers(&self) -> Covers {
        Covers { waiting: self.covers.waiting + self.left.len(), ..self.covers }
    }

    /// Asks about the next title, and remembers that it did; none when
    /// each was asked about. An error when the sources couldn't be asked at
    /// all: nothing's remembered of that title.
    pub async fn next(&mut self) -> Option<Result<Answer, PluginError>> {
        let title = self.left.front()?.clone();
        tracing::info!(done = self.of - self.left.len(), of = self.of, title = %title.title, "looking for covers");
        let answer = self.about(&title).await;
        if answer.is_ok() {
            self.left.pop_front();
        }
        Some(answer)
    }

    async fn about(&mut self, t: &Coverless) -> Result<Answer, PluginError> {
        let answer = |art, problems| Answer { id: t.id.clone(), title: t.title.clone(), art, problems };
        // Known before a source goes to the trouble of making one.
        let at = art::library_folder(&self.library_root, &t.dir);
        let writable = move || at.and_then(|at| palantarr_file_ops::probe_writable(&at).map_err(PluginError::upstream));
        if let Err(e) = off_runtime(writable).await? {
            let unwritable = |before| Asked { unwritable: true, ..before };
            self.remember(t, unwritable).await?;
            return Ok(answer(
                None,
                vec![format!("No cover can be kept beside it: its folder can't be written in: {e}")],
            ));
        }
        let item = ItemRef::new(self.media_type.clone(), t.id.clone());
        let titled = Titled {
            media_type: &self.media_type,
            external_ids: &t.external_ids,
            item: Some(FromPlugin { plugin: self.plugin.clone(), item }),
            asset_types: opens_as(&t.file),
        };
        let before = file_tags::record(&t.file).await?.and_then(|r| r.cover_asked);
        let before = before.filter(|a| !a.news(&self.sources, &t.external_ids)).map_or(0, |a| a.failed);
        let from_file = if before + 1 < TRIES { FromFile::UnlessFailed } else { FromFile::Always };
        let place = Place { library_root: &self.library_root, dir: &t.dir, taken: &self.taken };
        let sought = art::seek(&titled, &place, std::slice::from_ref(&t.wanted), from_file).await?;
        let failed = if sought.failed { (before + 1).min(TRIES) } else { 0 };
        let asked = |before: Asked| Asked {
            sources: self.sources.clone(),
            external_ids: t.external_ids.clone(),
            failed,
            unwritable: false,
            // Another title's, kept with this file, stay.
            taken: before.taken.into_iter().filter(|b| Some(&b.path) != t.art.as_ref()).chain(sought.taken).collect(),
        };
        self.remember(t, asked).await?;
        self.covers.found += usize::from(!sought.written.is_empty());
        let (root, dir, names) = (self.library_root.clone(), t.dir.clone(), t.wanted.there.clone());
        let look = move || art::in_folder(&root, &dir, &names.iter().map(String::as_str).collect::<Vec<_>>());
        let there = off_runtime(look).await?;
        self.covers.waiting += usize::from(there.is_none() && (1..TRIES).contains(&failed));
        let said = if there.is_some() { "A cover not had for it" } else { "No cover found for it" };
        let problems = sought.problems.into_iter().map(|why| format!("{said}: {why}")).collect();
        Ok(answer(there, problems))
    }

    /// How `t` was asked about, given how it was before, kept with its file
    /// as it is.
    async fn remember(&self, t: &Coverless, asked: impl FnOnce(Asked) -> Asked) -> Result<(), PluginError> {
        let records = Collection::<FileRecord>::default();
        let _held = records.held(&path::id(&t.file)).await?;
        let Some(record) = file_tags::record(&t.file).await? else { return Ok(()) };
        let asked = Some(asked(record.cover_asked.clone().unwrap_or_default()));
        if record.cover_asked == asked {
            return Ok(());
        }
        records.put(&FileRecord { cover_asked: asked, ..record }).await
    }
}

/// What a title's `file` opens as, a disc's included.
fn opens_as(file: &str) -> Vec<String> {
    let files = vec![ItemFile { name: file.to_owned(), ..Default::default() }];
    let mut item = Item { files, ..Default::default() };
    assets::populate_asset_types(&mut item);
    assets::with_discs(item).asset_types
}
