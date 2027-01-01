//! A manager's scheduled jobs: the scan, the RSS sync and the search.

use std::sync::Arc;

use palantarr_sdk::{
    Failure, Release,
    runtime::{self, PluginError},
};
use serde::Serialize;

use crate::coverless::Covers;
use crate::{Identifying, joined};

/// How long a manager's job may take: a real library's scan, or a search
/// for each of its wanted titles, outlasts the server's default minute.
pub const JOB_TIMEOUT_SECS: u64 = 3600;

/// How many of what a scan failed at, and skipped, its message names.
const EXAMPLES: usize = 3;

/// A library scan, as its job says it: the files scanned, those matched (if
/// the manager matches them to anything), the downloads imported, the titles
/// kept, each count with what it counts; the files waiting for a later
/// scan's catalogue; and what failed, which fails the job.
#[derive(Clone, Copy, Debug)]
pub struct Scanned<'a> {
    pub files: (usize, &'a str),
    pub matched: Option<(usize, &'a str)>,
    pub imported: usize,
    /// New files waiting for a person ([`scan_files`](crate::scan_files)).
    pub held: usize,
    /// The files that are extras of its titles ([`Extras`](crate::Extras)).
    pub extras: usize,
    /// The files found gone ([`Shelved::file_gone`](crate::Shelved::file_gone)).
    pub missing: usize,
    /// The library's files that can't be whole, and why
    /// ([`broken`](crate::broken)): said, and failing nothing.
    pub broken: &'a [String],
    /// The files it had no time to read, left for the next scans.
    pub unread: usize,
    /// The covers fetched for titles without one, and those still to be
    /// asked for by the next scans.
    pub covers: Covers,
    pub total: (usize, &'a str),
    /// Its identifying ([`Asking`](crate::Asking)).
    pub identifying: &'a Identifying,
    pub failures: &'a [String],
    /// What was passed over as nothing this manager keeps, a download or a
    /// library's folder, and why: said, and failing nothing.
    pub skipped: &'a [String],
}

/// The first of `lines` ([`EXAMPLES`]), and how many more there are.
pub(crate) fn a_few(lines: &[String]) -> String {
    let said = lines.iter().take(EXAMPLES).cloned().collect::<Vec<_>>().join("; ");
    match lines.len().saturating_sub(EXAMPLES) {
        0 => said,
        more => format!("{said}; and {more} more"),
    }
}

impl Scanned<'_> {
    /// Its counts, then how it ends ([`concluded`]).
    pub fn outcome(&self) -> palantarr_sdk::JobOutcome {
        let matched = self.matched.map(|(n, what)| format!(", {n} {what}")).unwrap_or_default();
        let ((scanned, files), (total, titles)) = (self.files, self.total);
        let mut said =
            format!("Scanned {scanned} {files}{matched}, {} import(s); {total} total {titles}.", self.imported);
        if self.extras > 0 {
            said = format!("{said} {} extra(s) with their titles.", self.extras);
        }
        if self.held > 0 {
            said = format!("{said} {} waiting for a person.", self.held);
        }
        if self.missing > 0 {
            said = format!("{said} {} file(s) gone from the library.", self.missing);
        }
        if !self.broken.is_empty() {
            said = format!("{said} {} file(s) can't be whole.", self.broken.len());
        }
        if self.unread > 0 {
            said = format!("{said} {} file(s) still to read, by the next scans.", self.unread);
        }
        if let Some(covers) = self.covers.said() {
            said = format!("{said} {covers}");
        }
        if let Some(waiting) = self.identifying.said() {
            said = format!("{said} {waiting}");
        }
        concluded(said, self.failures, self.broken, self.skipped)
    }
}

/// A scan that `said` its counts, as its job ends: a few examples of what
/// was skipped and what failed, which alone fails it; all of them, and of
/// what's broken, are its details.
pub fn concluded(
    mut said: String,
    failures: &[String],
    broken: &[String],
    skipped: &[String],
) -> palantarr_sdk::JobOutcome {
    if !skipped.is_empty() {
        said = format!("{said} {} skipped: {}.", skipped.len(), a_few(skipped));
    }
    let outcome = match failures {
        [] => palantarr_sdk::JobOutcome::ok(said),
        failed => palantarr_sdk::JobOutcome::failed(format!("{said} {} failed: {}.", failed.len(), a_few(failed))),
    };
    let all = |what: &str, lines: &[String]| lines.iter().map(|l| format!("{what}: {l}")).collect::<Vec<_>>();
    outcome.with_details([all("Failed", failures), all("Broken", broken), all("Skipped", skipped)].concat())
}

/// What a library scan did ([`Scans::scan_library_with`](crate::Scans::scan_library_with)).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct ScanSummary {
    pub scanned_files: usize,
    /// Those matched to something, where the manager matches its files
    /// ([`Scanning::matched`]).
    #[serde(default)]
    pub matched: usize,
    pub imported_downloads: usize,
    /// New files waiting for a person ([`scan_files`](crate::scan_files)).
    #[serde(default)]
    pub held: usize,
    /// The files that are extras of its titles ([`Extras`](crate::Extras)).
    #[serde(default)]
    pub extras: usize,
    /// The files found gone, their titles missing them.
    #[serde(default)]
    pub missing: usize,
    /// The library's files that can't be whole, and why.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub broken: Vec<String>,
    /// The files it had no time to read, left for the next scans.
    #[serde(default)]
    pub unread: usize,
    /// What came of looking for covers ([`coverless`](crate::coverless)).
    #[serde(default)]
    pub covers: Covers,
    /// The titles kept.
    pub total: usize,
    /// Its identifying ([`Asking::identifying`](crate::Asking::identifying)).
    #[serde(default)]
    pub identifying: Identifying,
    /// What failed, and why.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failures: Vec<String>,
    /// What was left alone, and why: downloads nothing here wants, another
    /// copy of a title kept.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<String>,
}

/// What a manager's scan counts, as its job says them (e.g. "video
/// file(s)", "movie(s)").
#[derive(Clone, Copy, Debug)]
pub struct Scanning {
    pub files: &'static str,
    /// What its matches are, if it matches its files to anything.
    pub matched: Option<&'static str>,
    pub titles: &'static str,
}

impl ScanSummary {
    /// The scan as its job says it, in `words`, failed when anything in
    /// it did.
    pub fn outcome(&self, words: &Scanning) -> palantarr_sdk::JobOutcome {
        Scanned {
            files: (self.scanned_files, words.files),
            matched: words.matched.map(|what| (self.matched, what)),
            imported: self.imported_downloads,
            held: self.held,
            extras: self.extras,
            missing: self.missing,
            broken: &self.broken,
            unread: self.unread,
            covers: self.covers,
            total: (self.total, words.titles),
            identifying: &self.identifying,
            failures: &self.failures,
            skipped: &self.skipped,
        }
        .outcome()
    }
}

/// What a search for a manager's wanted titles did.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct WantedSearch {
    pub searched: usize,
    pub grabbed: usize,
    pub skipped: usize,
}

impl WantedSearch {
    /// The search said as a job's outcome, of `what` (e.g. "wanted film(s)").
    pub fn said(&self, what: &str) -> String {
        format!("Searched {} {what}, grabbed {}, skipped {}.", self.searched, self.grabbed, self.skipped)
    }
}

/// What an RSS sync did: the releases in the feed, how many it grabbed,
/// and the indexers that failed to answer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct RssSyncSummary {
    pub releases: usize,
    pub grabbed: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failures: Vec<Failure>,
}

impl RssSyncSummary {
    /// The sync said as a job's outcome.
    pub fn said(&self) -> String {
        let done = format!("{} release(s) in the feed, grabbed {}.", self.releases, self.grabbed);
        match self.failures.as_slice() {
            [] => done,
            failures => format!("{done} Failed: {}.", joined(failures)),
        }
    }

    /// Both syncs' work, as one.
    pub fn and(mut self, other: RssSyncSummary) -> Self {
        self.releases += other.releases;
        self.grabbed += other.grabbed;
        self.failures.extend(other.failures);
        self
    }
}

/// A manager's scheduled jobs, each allowed [`JOB_TIMEOUT_SECS`]: its
/// `scan` (label and description) and RSS sync (`rss`, its description)
/// every 15 minutes, its `search` for what's wanted (id, label and
/// description) hourly, and the search again of what an indexer failed
/// ([`retry`](crate::retry)) when it's due.
pub fn jobs(scan: (&str, &str), rss: &str, search: (&str, &str, &str)) -> Vec<palantarr_sdk::ScheduledJob> {
    use palantarr_sdk::ScheduledJob;
    [
        ScheduledJob::every("scan", scan.0, 900).describe(scan.1),
        ScheduledJob::every("rss-sync", "RSS sync", 900).describe(rss),
        ScheduledJob::every(search.0, search.1, 3600).describe(search.2),
        ScheduledJob::every(crate::retry::JOB, "Search again", crate::retry::EVERY_SECS).describe(
            "Search again for a title whose search came to nothing while an indexer failed, once that indexer is asked again",
        ),
    ]
    .map(|j| j.timeout(JOB_TIMEOUT_SECS))
    .to_vec()
}

/// Runs the job [`jobs`] schedules by its `id`: the `scan`, the RSS sync
/// (`rss`, said as its outcome), the search (`search`: its id and the
/// job) or the search again (`retry`). Any other is
/// [`PluginError::Unsupported`]. Only the job run is awaited.
pub async fn run_job(
    id: &str,
    scan: impl Future<Output = Result<palantarr_sdk::JobOutcome, PluginError>>,
    rss: impl Future<Output = Result<RssSyncSummary, PluginError>>,
    search: (&str, impl Future<Output = Result<palantarr_sdk::JobOutcome, PluginError>>),
    retry: impl Future<Output = Result<palantarr_sdk::JobOutcome, PluginError>>,
) -> Result<palantarr_sdk::JobOutcome, PluginError> {
    match id {
        "scan" => scan.await,
        "rss-sync" => Ok(palantarr_sdk::JobOutcome::ok(rss.await?.said())),
        crate::retry::JOB => retry.await,
        _ if id == search.0 => search.1.await,
        _ => Err(PluginError::Unsupported),
    }
}

/// Reads the indexers' feed (their latest releases, back to the newest
/// each gave the last time: [`indexers::feed`](crate::indexers::feed))
/// once and offers it to each of `targets` with `grab`, which says how
/// many it grabbed. With no targets nothing is asked; an error stops the
/// sync. Indexers that failed or were held are said beside what the
/// others gave.
pub async fn rss_sync<T, F: Future<Output = Result<usize, PluginError>>>(
    host: &runtime::Host,
    media_type: &str,
    targets: Vec<T>,
    mut grab: impl FnMut(T, Arc<[Release]>) -> F,
) -> Result<RssSyncSummary, PluginError> {
    if targets.is_empty() {
        return Ok(RssSyncSummary::default());
    }
    let (feed, failures) = crate::indexers::feed(host, media_type).await.map_err(PluginError::upstream)?;
    let feed: Arc<[Release]> = feed.into();
    let failures = crate::catalogue::set_up(&failures).cloned().collect();
    let mut summary = RssSyncSummary { releases: feed.len(), grabbed: 0, failures };
    for t in targets {
        summary.grabbed += grab(t, feed.clone()).await?;
    }
    Ok(summary)
}

/// Searches for each of `targets` in turn with `grab` (whether it grabbed
/// one), counting; an error stops the search.
pub async fn search_each<T, F: Future<Output = Result<bool, PluginError>>>(
    targets: impl IntoIterator<Item = T>,
    mut grab: impl FnMut(T) -> F,
) -> Result<WantedSearch, PluginError> {
    let mut summary = WantedSearch::default();
    for t in targets {
        summary.searched += 1;
        if grab(t).await? {
            summary.grabbed += 1;
        } else {
            summary.skipped += 1;
        }
    }
    Ok(summary)
}
