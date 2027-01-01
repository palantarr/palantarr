//! Scanning the library: each comic file kept, a new one identified (or
//! held for a person), one moved known by its hash; then the downloads the
//! wanted comics name imported.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use chrono::Utc;
use palantarr_manager::file_tags;
use palantarr_manager::{
    Bytes, Described, Downloads, Judge, Keeper, OfBytes, Reader, Says, ScanSummary, Scanning, Scans, any_of,
};
use palantarr_sdk::runtime::PluginError;
use palantarr_titles::{comic, quality::parse_quality};

use crate::record::{issue_among, issue_of_another_year, names_comic};
use crate::{ComicRecord, Comics, ComicsConfig, ID, MEDIA_TYPE, comic_id, identify, title_of};

/// What a file is, as identified (or as its name says, when nothing
/// identified it).
#[derive(Clone, Debug, Default)]
pub struct Issue {
    pub series: String,
    pub volume: Option<u32>,
    pub number: Option<String>,
    pub year: Option<i32>,
    pub external_ids: BTreeMap<String, String>,
}

impl Issue {
    /// `c`, the candidate identify named the file at `path` as; none, its
    /// name as it is.
    pub(crate) fn of(c: Option<palantarr_sdk::Candidate>, path: &Path) -> Self {
        if let Some(c) = c {
            let (volume, number) = c.parts.first().map(|p| identify::of_part(p)).unwrap_or_default();
            return Issue { series: c.title, volume, number, year: c.year, external_ids: c.external_ids };
        }
        let p = comic::parse(&path.to_string_lossy());
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let series = if p.series.is_empty() { stem } else { p.series };
        Issue { series, volume: p.volume, number: p.number, year: p.year, external_ids: p.external_ids }
    }

    /// Whether kept comic `c`'s year is its: by an id both carry, else the
    /// same, or one of them not said.
    pub(crate) fn agrees(&self, c: &ComicRecord) -> bool {
        palantarr_titles::ids::agree(&c.about.external_ids, &self.external_ids) == Some(true)
            || c.about.year.is_none()
            || self.year.is_none()
            || c.about.year == self.year
    }

    /// As a person is asked whether a file is it.
    fn candidate(&self) -> palantarr_sdk::Candidate {
        palantarr_sdk::Candidate {
            media_type: MEDIA_TYPE.into(),
            title: self.series.clone(),
            year: self.year,
            external_ids: self.external_ids.clone(),
            parts: identify::part(self.volume, self.number.as_deref()).into_iter().collect(),
            confidence: palantarr_manager::assist::ASK_BELOW,
            ..Default::default()
        }
    }

    pub(crate) fn title(&self) -> String {
        title_of(&self.series, self.volume, self.number.as_deref())
    }

    pub(crate) fn id(&self) -> String {
        comic_id(&self.series, self.volume, self.number.as_deref(), self.year)
    }
}

impl Scans for Comics {
    const SCANNING: Scanning =
        Scanning { files: "comic file(s)", matched: Some("identified as new"), titles: "comic(s)" };

    /// Keeps each comic file under `lib_root`: those it doesn't have yet
    /// are identified together ([`identify`]), as one `identify` call is,
    /// and kept, or wait for a person when it isn't sure of them
    /// ([`palantarr_manager::scan_files`]); one whose file moved is known
    /// by its hash.
    async fn scan_root(
        &self,
        cfg: &ComicsConfig,
        lib_root: &Path,
        asking: &mut palantarr_manager::Asking,
        summary: &mut ScanSummary,
    ) -> Result<(), PluginError> {
        let mut judge = Judge::new(MEDIA_TYPE);
        // Read once, and kept current as the scan writes.
        let mut kept = self.comics.list().await?;
        let found: Vec<(PathBuf, String)> =
            palantarr_manager::files_in(lib_root, 5, comic::is_comic_file, &mut summary.failures)
                .await
                .into_iter()
                .filter_map(|p| {
                    let rel = p.strip_prefix(lib_root).ok()?.to_string_lossy().replace('\\', "/");
                    Some((p, rel))
                })
                .collect();
        summary.scanned_files += found.len();
        let found = self.read_files(cfg, lib_root, found, &mut kept, summary).await?;
        let (named, archives) = self.identified(cfg, &found, &mut kept, asking, summary).await?;

        for (Found { path, rel, bytes, changed }, c) in found.into_iter().zip(named) {
            use palantarr_manager::Scan;
            let c = match c {
                Scan::Kept => {
                    let Some(mut rec) = kept.iter().find(|k| k.file_path.as_deref() == Some(&*rel)).cloned() else {
                        continue;
                    };
                    if rec.about.art.is_none() || changed {
                        rec.about.art = self.art_of(cfg, &rec.about.title, &rel, true).await;
                    }
                    if changed || rec.age_rating.is_none() {
                        rec = rec.with_archive(archives.get(&path));
                    }
                    rec.took(bytes);
                    self.comics.keep(&mut kept, rec).await?;
                    continue;
                }
                Scan::Held => {
                    summary.held += 1;
                    continue;
                }
                Scan::New(c) => c,
            };
            summary.matched += usize::from(c.is_some());
            let issue = Issue::of(c, &path);
            let existing = palantarr_manager::of_these_bytes(&kept, lib_root, &rel, |k| k.is_of(&bytes))
                .await?
                .or_else(|| issue_among(&kept, &issue));
            // Of another year than the one of its name: a person says. With
            // nobody to, it's that one: a cover's year isn't its series'.
            let another = issue_of_another_year(&kept, &issue).filter(|_| existing.is_none());
            if let Some(c) = another
                && self.asked_of_its_year(&path, &issue, c).await?
            {
                summary.held += 1;
                continue;
            }
            let existing = existing.or(another);
            // Another copy of a comic kept as a file still there: the
            // record stays with that one.
            if let Some(e) = existing
                && let kept_as = e.file_path.as_deref()
                && let Some(why) = palantarr_manager::another_copy(lib_root, &rel, &e.about.title, kept_as).await?
            {
                summary.skipped.push(why);
                continue;
            }
            let quality = palantarr_titles::quality::label_of(&path.to_string_lossy());
            let mut rec = scanned(existing, issue, rel.clone(), quality);
            rec.about.art = self.art_of(cfg, &rec.about.title, &rel, false).await;
            rec = rec.with_archive(archives.get(&path));
            rec.took(bytes);
            if let Err(e) = judge.settle(&mut rec).await {
                summary.failures.push(format!("{}: {e}", rec.about.title));
            }
            self.comics.keep(&mut kept, rec).await?;
        }
        Ok(())
    }

    /// Imports the finished downloads in `cfg.downloads_root` wanted comics
    /// name.
    async fn import_downloads(&self, cfg: &ComicsConfig, summary: &mut ScanSummary) -> Result<(), PluginError> {
        let downloads = Downloads::under(&cfg.downloads_root, comic::is_comic_file, &mut summary.failures).await;
        let name = |path: &Path| path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let names = |path: &Path| {
            let name = name(path);
            (Says { year: comic::parse(&name).year, ..Default::default() }, names_comic(&name))
        };
        let quality = |path: PathBuf| std::future::ready(parse_quality(&name(&path)));
        let import = |path: PathBuf, comic| async move { self.import_file(cfg, &path, comic, true, None).await };
        self.comics.import_arrivals(self, downloads, names, quality, import, summary).await
    }
}

/// A comic file in the library, read.
#[derive(Debug)]
struct Found {
    path: PathBuf,
    /// Relative to the library.
    rel: String,
    bytes: Bytes,
    /// Whether the comic kept there last read it otherwise.
    changed: bool,
}

impl Comics {
    /// Whether the library's file at `path`, read as `issue`, waits for a
    /// person to say if it's `kept`, of another year.
    async fn asked_of_its_year(&self, path: &Path, issue: &Issue, kept: &ComicRecord) -> Result<bool, PluginError> {
        let candidates = vec![Self::candidate(kept), issue.candidate()];
        let said = issue.year.map(|y| y.to_string()).unwrap_or_default();
        let asks = format!("it reads as {said}; {}", any_of(&[kept]));
        palantarr_manager::wait_for_person(ID, &kept.about.title, path, candidates, &asks, &self.history).await
    }

    /// Those of the files `found` in the library at `root` it could read
    /// ([`Reader::read`]), each of `kept` whose file was moved to another's
    /// place now there ([`palantarr_manager::Reading::follow`]).
    async fn read_files(
        &self,
        cfg: &ComicsConfig,
        root: &Path,
        found: Vec<(PathBuf, String)>,
        kept: &mut Vec<ComicRecord>,
        summary: &mut ScanSummary,
    ) -> Result<Vec<Found>, PluginError> {
        let tags = file_tags::library_tags().await?;
        let mut reader = Reader::new(&cfg.own, root, &tags);
        let mut read = vec![];
        for (path, rel) in found {
            let holding = kept.iter().find(|c| c.file_path.as_deref() == Some(&*rel));
            let Some(bytes) = reader.read(&rel, holding, summary).await else { continue };
            let changed = holding.is_some_and(|c| c.changed(&bytes));
            read.push(Found { path, rel, bytes, changed });
        }
        let bytes = read.iter().map(|f| (f.rel.as_str(), &f.bytes));
        cfg.own.follow(&self.comics, &self.history, kept, root, bytes).await?;
        Ok(read)
    }

    /// The scan's comic files `found` (each with its place in the
    /// library), read: those kept (among `kept`) without catalogue ids
    /// identified again, and kept so; the new ones identified together
    /// ([`palantarr_manager::scan_files`]), each what it was found to be;
    /// and the archives read, those of the files changed and of the kept
    /// not read for their rating yet too. The catalogue asked as the scan's
    /// `asking` asks it.
    async fn identified(
        &self,
        cfg: &ComicsConfig,
        found: &[Found],
        kept: &mut Vec<ComicRecord>,
        asking: &mut palantarr_manager::Asking,
        summary: &mut ScanSummary,
    ) -> Result<(Vec<palantarr_manager::Scan>, HashMap<PathBuf, palantarr_probe::Archive>), PluginError> {
        let holding = |rel: &str| kept.iter().find(|c| c.file_path.as_deref() == Some(rel));
        let asked: Vec<_> = found
            .iter()
            .map(|f| holding(&f.rel).is_none().then(|| (f.path.clone(), comic::parse(&f.rel).external_ids)))
            .collect();
        let unnamed: Vec<_> = found
            .iter()
            .filter_map(|f| {
                let kept = holding(&f.rel).filter(|c| c.about.external_ids.is_empty())?;
                Some((f.path.clone(), kept))
            })
            .collect();
        let roots = cfg.roots();
        let again = found.iter().filter(|f| f.changed || holding(&f.rel).is_some_and(|c| c.age_rating.is_none()));
        let read = asked.iter().flatten().map(|(p, _)| p).chain(unnamed.iter().map(|(p, _)| p));
        let read = read.chain(again.map(|f| &f.path));
        let archives = identify::archives(read.cloned().collect()).await;
        let again = palantarr_manager::identify_kept(
            MEDIA_TYPE,
            unnamed,
            ComicRecord::named,
            |item| identify::identify(item, &archives, kept, &roots),
            asking,
        )
        .await?;
        for c in again {
            self.comics.keep(kept, c).await?;
        }
        let named = palantarr_manager::scan_files(
            ID,
            MEDIA_TYPE,
            &asked,
            &self.history,
            |item| identify::identify(item, &archives, kept, &roots),
            asking,
            &mut summary.failures,
        )
        .await?;
        Ok((named, archives))
    }
}

/// The record for a file scanned at `rel` as `issue`, keeping what
/// `existing` (the same comic, kept) has that the scan doesn't say.
fn scanned(existing: Option<&ComicRecord>, issue: Issue, rel: String, quality: String) -> ComicRecord {
    let kept = existing.cloned().unwrap_or_default();
    let mut external_ids = kept.about.external_ids.clone();
    external_ids.extend(issue.external_ids.clone());
    let id = existing.map_or_else(|| issue.id(), |e| e.id.clone());
    let (series, title) = match existing {
        Some(e) => (e.series.clone(), e.about.title.clone()),
        None => (issue.series.clone(), issue.title()),
    };
    ComicRecord {
        id,
        about: Described { title, year: issue.year.or(kept.about.year), external_ids, ..kept.about },
        series,
        volume: issue.volume.or(kept.volume),
        number: issue.number.or(kept.number),
        status: "owned".into(),
        quality: Some(quality),
        grabs: kept.grabs.held(kept.file_path.as_deref() == Some(rel.as_str())),
        file_path: Some(rel),
        updated_at: Utc::now().to_rfc3339(),
        ..kept
    }
}
