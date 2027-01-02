//! What a scan imports of the downloads folder: for each episode, the best
//! file waiting for it, and in a held one's place only an upgrade of it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use palantarr_manager::{Arrival, Choice, Imports, Judge, Says, ScanSummary, Whose};
use palantarr_sdk::{answering::Patience, runtime::PluginError};

use crate::downloads::{By, EpisodeFile, Import, Slot, download_names, names_in};
use crate::record::whose;
use crate::scan::entries_of;
use crate::{EpisodeRecord, MEDIA_TYPE, SeriesRecord, Tv, TvConfig};

/// A file waiting in the downloads folder's `entry`, and the episodes it
/// is of the series `series`.
struct Waiting {
    entry: PathBuf,
    series: String,
    slot: EpisodeFile,
    arrival: Arrival,
}

/// What a scan takes of the files waiting.
#[derive(Default)]
pub(crate) struct Taking {
    /// Each file taken, and the episodes it's taken for.
    episodes: BTreeMap<PathBuf, BTreeSet<u32>>,
    /// The files whose episodes are known, taken or not.
    placed: BTreeSet<PathBuf>,
    /// Whether the others are looked at too.
    unplaced: bool,
}

impl Taking {
    /// Whether `file` is imported, or looked at to find its episodes.
    pub(crate) fn takes(&self, file: &Path) -> bool {
        self.episodes.contains_key(file) || (self.unplaced && !self.placed.contains(file))
    }

    /// `slot`, `file`'s, with only the episodes it's taken for.
    pub(crate) fn of(&self, file: &Path, mut slot: EpisodeFile) -> EpisodeFile {
        // One that goes by its day is a single episode's.
        if let Some(taken) = self.episodes.get(file).filter(|_| slot.air_date.is_none()) {
            slot.episodes.retain(|e| taken.contains(e));
        }
        slot
    }

    /// Whether the episodes of any file of `entry` are known.
    pub(crate) fn knows_of(&self, entry: &Path) -> bool {
        self.placed.iter().any(|file| file.starts_with(entry))
    }

    /// Whether any file of `entry` is taken.
    fn any_of(&self, entry: &Path) -> bool {
        self.episodes.keys().any(|file| file.starts_with(entry))
    }
}

/// What's left alone and what couldn't be judged, each with why.
#[derive(Default)]
struct Left {
    /// The files, by their entry and why.
    skipped: BTreeMap<(PathBuf, String), Vec<PathBuf>>,
    /// The series whose files couldn't be judged, and why.
    unjudged: Vec<(String, PluginError)>,
}

impl Left {
    fn said(self, summary: &mut ScanSummary) {
        for (series, e) in self.unjudged {
            summary.unjudged(&series, &e);
        }
        for ((entry, why), files) in self.skipped {
            summary.skipped.push(match files.as_slice() {
                [file] => format!("{}: {why}", file.display()),
                files => format!("{}: {} files: {why}", entry.display(), files.len()),
            });
        }
    }
}

impl Tv {
    /// Imports the completed downloads in `cfg.downloads_root` matching
    /// series kept: each episode's best file, then, of what's left, the
    /// best of an episode whose own couldn't be, until there's nothing
    /// more to take.
    pub(crate) async fn import_arrivals(&self, cfg: &TvConfig, summary: &mut ScanSummary) -> Result<(), PluginError> {
        let root = Path::new(&cfg.downloads_root);
        if self.series.count(&SeriesRecord::monitored()).await? == 0 {
            return Ok(());
        }
        let patience = Patience::default();
        let at = root.to_path_buf();
        let arrived = patience.with(root, async {
            match palantarr_manager::off_runtime(move || at.is_dir()).await? {
                true => Ok::<_, PluginError>(entries_of(root, &mut summary.failures).await),
                false => Ok(vec![]),
            }
        });
        let entries = match arrived.await {
            Ok(entries) => entries?,
            Err(silent) => {
                summary.failures.push(silent.to_string());
                return Ok(());
            }
        };
        let series = self.series.list().await?;
        let mut waiting = vec![];
        for entry in &entries {
            waiting.extend(self.waiting_in(root, &series, entry).await);
        }
        let mut taking = Taking { unplaced: true, ..Default::default() };
        taking.placed.extend(waiting.iter().map(|w| w.arrival.path.clone()));
        let mut judge = Judge::new(MEDIA_TYPE);
        loop {
            let left = self.choose(&mut judge, &waiting, &mut taking).await?;
            for entry in entries.iter().filter(|e| taking.unplaced || taking.any_of(e)) {
                self.import_entry(cfg, &series, entry, &taking, summary).await;
            }
            if taking.episodes.is_empty() {
                left.said(summary);
                return Ok(());
            }
            waiting.retain(|w| !taking.episodes.contains_key(&w.arrival.path));
            taking.unplaced = false;
        }
    }

    /// Imports what's `taking` of the download `entry`, counted in
    /// `summary`.
    async fn import_entry(
        &self,
        cfg: &TvConfig,
        series: &[SeriesRecord],
        entry: &Path,
        taking: &Taking,
        summary: &mut ScanSummary,
    ) {
        match self.import_download(cfg, series, entry, None, By::Scan(taking)).await {
            Ok(Import::Done(res)) => {
                summary.imported_downloads += res.imported_files;
                summary.held += res.held;
            }
            Ok(Import::NotOurs(why)) => {
                tracing::debug!(download = %entry.display(), %why, "skipped tv download");
                summary.skipped.push(format!("{}: {why}", entry.display()));
            }
            Err(e) => summary.failures.push(format!("{}: {e}", entry.display())),
        }
    }

    /// The files of `entry`, in the downloads folder `root`, whose episodes
    /// of one of `series` are known. One that can't be read has none: its
    /// import says why.
    async fn waiting_in(&self, root: &Path, series: &[SeriesRecord], entry: &Path) -> Vec<Waiting> {
        let files = palantarr_manager::downloaded(entry, Self::imports).await.unwrap_or_default(); // told: by its import
        if files.is_empty() {
            return vec![];
        }
        let (title, year, ids) = download_names(&files, entry);
        let says = Says { external_ids: ids, year, releases: names_in(root, entry, &files) };
        let Whose::One(rec) = whose(series, None, &title, &says) else { return vec![] };
        let extras = palantarr_manager::extras_brought(entry, &files);
        let mut waiting = vec![];
        for file in files.into_iter().filter(|f| !extras.contains(f)) {
            // told: by its import, as one whose episodes aren't known.
            if let Ok(Slot::Episodes(slot)) = self.slot_of(rec, &file).await {
                let arrival = Arrival::new(root, file, &slot.quality);
                waiting.push(Waiting { entry: entry.to_owned(), series: rec.id.clone(), slot, arrival });
            }
        }
        waiting
    }

    /// Which of `waiting` are imported now, and for which episodes, kept in
    /// `taking`; what's left, as things stand.
    async fn choose(&self, judge: &mut Judge, waiting: &[Waiting], taking: &mut Taking) -> Result<Left, PluginError> {
        taking.episodes.clear();
        let mut left = Left::default();
        let mut by_series: BTreeMap<&str, Vec<&Waiting>> = BTreeMap::new();
        for w in waiting {
            by_series.entry(&w.series).or_default().push(w);
        }
        for (id, files) in by_series {
            let Some(rec) = self.series.get(id).await? else { continue };
            for (part, files) in by_episode(&rec, &files) {
                let arrivals: Vec<Arrival> = files.iter().map(|w| w.arrival.clone()).collect();
                match episode_choice(judge, &rec, &part, &arrivals).await {
                    Ok(Choice::Take(i)) => {
                        taking.episodes.entry(arrivals[i].path.clone()).or_default().insert(part.number());
                    }
                    Ok(Choice::Leave(why)) => {
                        for (w, why) in files.iter().zip(why) {
                            let said = left.skipped.entry((w.entry.clone(), why)).or_default();
                            // Once, though it's of several episodes.
                            if said.last() != Some(&w.arrival.path) {
                                said.push(w.arrival.path.clone());
                            }
                        }
                    }
                    Err(e) => {
                        left.unjudged.push((rec.about.title.clone(), e));
                        break;
                    }
                }
            }
        }
        Ok(left)
    }
}

/// An episode files wait for: one by its season and number, or one not
/// known yet by the day it aired.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    Numbered(u32, u32),
    Aired(String),
}

impl Part {
    /// Its number in its season; 0 where it's not known yet.
    fn number(&self) -> u32 {
        match self {
            Part::Numbered(_, e) => *e,
            Part::Aired(_) => 0,
        }
    }
}

/// `files`, by the episodes of `rec` they're of.
fn by_episode<'a>(rec: &SeriesRecord, files: &[&'a Waiting]) -> BTreeMap<Part, Vec<&'a Waiting>> {
    let mut parts: BTreeMap<Part, Vec<&Waiting>> = BTreeMap::new();
    for w in files {
        let slot = &w.slot;
        let of = match &slot.air_date {
            Some(day) => vec![match rec.aired_on(day) {
                Some((season, e)) => Part::Numbered(season, e.episode_number),
                None => Part::Aired(day.clone()),
            }],
            None => slot.episodes.iter().map(|e| Part::Numbered(slot.season, *e)).collect(),
        };
        for part in of {
            parts.entry(part).or_default().push(w);
        }
    }
    parts
}

/// Which of `waiting` is imported as `part` of `rec` ([`Judge::choose`]);
/// none over a file held of one that isn't monitored.
async fn episode_choice(
    judge: &mut Judge,
    rec: &SeriesRecord,
    part: &Part,
    waiting: &[Arrival],
) -> Result<Choice, PluginError> {
    let held = match part {
        Part::Numbered(season, number) => rec.episode(*season, *number).filter(|e| e.has_file),
        Part::Aired(_) => None,
    };
    let gone = match part {
        Part::Numbered(season, number) => rec.episode(*season, *number).is_some_and(|e| e.missing_from.is_some()),
        Part::Aired(_) => false,
    };
    if gone {
        let why = "its file is gone from the library, and it isn't asked for again";
        return Ok(Choice::Leave(vec![why.into(); waiting.len()]));
    }
    if held.is_some_and(|e| !(rec.monitored && e.monitored)) {
        return Ok(Choice::Leave(vec!["here already, and not monitored".into(); waiting.len()]));
    }
    judge.choose(rec.profile_named(), held.map(EpisodeRecord::on_hand), waiting).await
}
