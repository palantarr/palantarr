//! What a run of yt-dlp wrote and how it ended, however it ran, and why it
//! failed as a person is told it: sites change under a pinned yt-dlp every
//! few weeks, and a failure of that kind says a newer one is needed and
//! where it's changed, never changing it by itself.

use palantarr_downloader::prelude::*;

/// How old a yt-dlp is, in days, before yt-dlp itself advises a newer one.
const OLD_AFTER: i64 = 90;
/// What yt-dlp writes when a site has changed past what it can read.
const OUTGROWN: [&str; 4] = [
    "challenge solving failed",
    "Signature solving failed",
    "The page needs to be reloaded",
    "Confirm you are on the latest version",
];
/// Where yt-dlp's own words turn to filing a report with its developers.
const REPORT: &str = "; please report this issue on";

/// What a run of yt-dlp wrote and how it ended, however it ran.
#[derive(Clone, Debug, Default)]
pub struct Ran {
    /// It exited with 0.
    pub ok: bool,
    /// How it ended, said of it: `exited with 1`.
    pub ended: String,
    /// Its standard output's lines.
    pub out: Vec<String>,
    /// Its standard error's lines (a launch's last few).
    pub errors: Vec<String>,
    /// It ran through the server's launcher, not here.
    pub launched: bool,
}

impl Ran {
    /// Why it failed: its last error, or failing one what it last wrote to
    /// standard error, or how it ended; where a newer yt-dlp is likely
    /// needed, saying so and where it's changed first.
    pub fn why(&self, what: &str) -> String {
        let said: Vec<&str> = self.errors.iter().map(|l| l.trim()).filter(|l| !l.is_empty()).collect();
        let said = match said.iter().rfind(|l| l.starts_with("ERROR:")) {
            Some(error) => error.split(REPORT).next().unwrap_or(error).to_owned(),
            None => said.join("\n"),
        };
        let tail: String = said.chars().rev().take(240).collect::<Vec<_>>().into_iter().rev().collect();
        let why = if tail.is_empty() { format!("{what} {}", self.ended) } else { tail };
        if self.outgrown() {
            let how = newer(self.launched);
            return format!("This yt-dlp likely can't read the site as it is now: a newer one is needed. {how} {why}");
        }
        why
    }

    /// Whether what it wrote says the site has changed past this yt-dlp:
    /// its own words for it, or a refusal by an old one.
    pub fn outgrown(&self) -> bool {
        let wrote = |what: &str| self.errors.iter().any(|l| l.contains(what));
        OUTGROWN.into_iter().any(wrote) || (wrote("HTTP Error 403") && wrote("is older than 90 days"))
    }

    /// The last thing it printed that isn't a progress line.
    pub fn printed(&self) -> Option<String> {
        self.out.iter().map(|l| l.trim()).rfind(|l| !l.is_empty() && !l.starts_with('[')).map(str::to_owned)
    }
}

/// Where a newer yt-dlp is given: `launched`, its approval; here, the
/// image or the setting.
fn newer(launched: bool) -> &'static str {
    if launched {
        "On the Plugins page, update this plugin, or revoke its yt-dlp and approve a newer one by its path."
    } else {
        "Update this plugin's image, or set “yt-dlp binary” in its settings to a newer one's path."
    }
}

/// What to know of yt-dlp `version` (its release's date) on `today`: past
/// [`OLD_AFTER`] days, that sites may have changed past it, and where a
/// newer one is given.
pub fn aged(version: &str, today: chrono::NaiveDate, launched: bool) -> Option<String> {
    let date = version.trim().get(..10)?;
    let released = chrono::NaiveDate::parse_from_str(date, "%Y.%m.%d").ok()?;
    let days = (today - released).num_days();
    (days > OLD_AFTER).then(|| format!("{days} days old, so some sites may fail. {}", newer(launched)))
}

/// How far a download has got, in percent, from one of yt-dlp's
/// `[download]  42.3% of …` lines.
pub fn progress_of(line: &str) -> Option<f64> {
    let rest = line.trim_start().strip_prefix("[download]")?;
    rest.split_whitespace().next()?.strip_suffix('%')?.parse().ok()
}

/// `job`, ended as `ran` says: completed, at the file yt-dlp printed last
/// (`--print after_move:filepath`), or failed with why. One completed by a
/// yt-dlp the site has outgrown may lack its best formats: its note.
pub fn finish(job: &mut DownloadJob, ran: &Ran) {
    job.updated_at = chrono::Utc::now();
    if !ran.ok {
        job.fail(ran.why("yt-dlp"));
        return;
    }
    job.note = ran.outgrown().then(|| {
        format!("Some of its formats may be missing: this yt-dlp can't read all of the site. {}", newer(ran.launched))
    });
    job.status = JobStatus::Completed;
    job.progress = 100.0;
    job.path = ran.printed();
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    /// What yt-dlp wrote as it failed, and what's told of it.
    #[derive(Deserialize)]
    struct Case {
        name: String,
        errors: Vec<String>,
        /// A newer yt-dlp is likely needed.
        stale: bool,
        /// yt-dlp's own words, as told.
        said: String,
    }

    #[test]
    fn a_failure_of_a_yt_dlp_gone_stale_says_a_newer_one_is_needed_and_where() {
        let cases: Vec<Case> = serde_json::from_str(include_str!("../tests/failures.json")).unwrap();
        for c in cases {
            for (launched, place) in [(false, "yt-dlp binary"), (true, "approve a newer one")] {
                let ran = Ran { errors: c.errors.clone(), launched, ..Default::default() };
                let mut job = DownloadJob::new("i", "u", "t", false);
                finish(&mut job, &ran);
                let why = job.error.unwrap_or_default();
                assert_eq!(why.contains("a newer one is needed"), c.stale, "{}: {why}", c.name);
                assert_eq!(why.contains(place), c.stale, "{}: {why}", c.name);
                assert!(why.ends_with(&c.said), "{}: {why}", c.name);
                assert!(!why.contains("$deno$stdin") && !why.contains("yt-dlp -U"), "{}: {why}", c.name);
            }
        }
    }

    #[test]
    fn a_download_finished_by_a_yt_dlp_gone_stale_says_what_may_be_missing() {
        let cases: Vec<Case> = serde_json::from_str(include_str!("../tests/failures.json")).unwrap();
        let solver = cases.into_iter().next().unwrap();
        let mut job = DownloadJob::new("i", "u", "t", false);
        finish(&mut job, &Ran { ok: true, errors: solver.errors, ..Default::default() });
        let told = job.download("media-page");
        assert_eq!((told.status.as_str(), told.error), ("completed", None));
        let note = told.note.unwrap_or_default();
        assert!(note.contains("formats may be missing") && note.contains("yt-dlp binary"), "{note}");
        // Fetched again by a newer one, there's nothing to know.
        finish(&mut job, &Ran { ok: true, ..Default::default() });
        assert_eq!(job.note, None);
    }

    #[test]
    fn an_old_yt_dlp_is_said_to_be_old() {
        let day = |d: &str| d.parse::<chrono::NaiveDate>().unwrap();
        assert_eq!(aged("2026.12.12", day("2027-03-12"), false), None);
        let old = aged("2026.12.12\n", day("2027-03-13"), false).unwrap();
        assert!(old.starts_with("91 days old") && old.contains("yt-dlp binary"), "{old}");
        assert!(aged("2026.12.12.232800", day("2027-06-01"), true).unwrap().contains("approve a newer one"));
        assert_eq!(aged("a build of my own", day("2027-06-01"), false), None);
    }

    #[test]
    fn a_progress_line_says_how_far_a_download_has_got() {
        assert_eq!(progress_of("[download]  42.3% of   10.00MiB at  1.00MiB/s ETA 00:05"), Some(42.3));
        assert_eq!(progress_of("[download] 100% of 10.00MiB"), Some(100.0));
        for not in ["[download] Destination: a.mkv", "/media/a [x].mkv", "[Merger] Merging", ""] {
            assert_eq!(progress_of(not), None, "{not}");
        }
    }

    #[test]
    fn a_run_ends_a_job_at_the_file_it_printed_or_with_what_it_last_said() {
        let lines = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let mut job = DownloadJob::new("i", "u", "t", false);
        let out = lines(&["[download] 100% of 1MiB", "/dl/a [x].mkv", "[download] 100%", ""]);
        finish(&mut job, &Ran { ok: true, out, ..Default::default() });
        assert_eq!(
            (job.status, job.path.as_deref(), job.progress),
            (JobStatus::Completed, Some("/dl/a [x].mkv"), 100.0)
        );

        let mut job = DownloadJob::new("i", "u", "t", false);
        let errors = lines(&["WARNING: slow", "", &format!("ERROR: {}", "x".repeat(300))]);
        finish(&mut job, &Ran { ok: false, ended: "exited with 1".into(), errors, ..Default::default() });
        let error = job.error.unwrap_or_default();
        assert!(error.ends_with("xxx") && error.chars().count() == 240, "the last of what it said: {error}");
        let mut job = DownloadJob::new("i", "u", "t", false);
        finish(&mut job, &Ran { ok: false, ended: "was stopped".into(), ..Default::default() });
        assert_eq!(job.error.as_deref(), Some("yt-dlp was stopped"));
    }
}
