//! Scheduled jobs' leases (one runner per slot) and run history.

use chrono::{DateTime, Utc};
use palantarr_sdk::JobOutcome;
use sqlx::FromRow;

use crate::{Result, Store};

/// Maximum number of recent job runs retained in SQLite.
const MAX_STORED_RUNS: i64 = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobRun {
    pub id: i64,
    pub plugin: String,
    pub job_id: String,
    pub started_at: DateTime<Utc>,
    pub finished_at: DateTime<Utc>,
    pub ok: bool,
    pub message: String,
    pub duration_ms: i64,
    /// How many lines of details are kept ([`Store::job_run_details`]).
    pub details: i64,
}

/// A lease that ran out without its run ending: whoever held it is gone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LapsedLease {
    pub plugin: String,
    pub job_id: String,
    pub owner: String,
    pub started_at: DateTime<Utc>,
    pub leased_until: DateTime<Utc>,
}

/// `at` as it's stored, so that later ones sort after it.
fn stored(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(chrono::SecondsFormat::Micros, true)
}

fn read(at: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(at).map_or_else(|_| Utc::now(), |d| d.with_timezone(&Utc))
}

#[derive(FromRow)]
struct RunRow {
    id: i64,
    plugin: String,
    job_id: String,
    started_at: String,
    finished_at: String,
    ok: i64,
    message: String,
    duration_ms: i64,
    details: i64,
}

impl From<RunRow> for JobRun {
    fn from(r: RunRow) -> Self {
        JobRun {
            id: r.id,
            plugin: r.plugin,
            job_id: r.job_id,
            started_at: read(&r.started_at),
            finished_at: read(&r.finished_at),
            ok: r.ok != 0,
            message: r.message,
            duration_ms: r.duration_ms,
            details: r.details,
        }
    }
}

impl Store {
    /// Atomically acquires the lease for `(plugin, job_id)` if:
    /// 1. No other replica holds an unexpired lease (`leased_until <= now`), AND
    /// 2. If `due_before` is `Some(cutoff)`, the job has not already run at or
    ///    after `cutoff` (`last_run_at IS NULL OR last_run_at <= cutoff`).
    ///
    /// Passing `due_before = None` is used for explicit admin manual runs
    /// (still mutually exclusive with any in-flight lease).
    ///
    /// Returns `Ok(true)` if this caller acquired the lease and should run the job.
    pub async fn try_acquire_job_lease(
        &self,
        plugin: &str,
        job_id: &str,
        owner: &str,
        now: DateTime<Utc>,
        leased_until: DateTime<Utc>,
        due_before: Option<DateTime<Utc>>,
    ) -> Result<bool> {
        let (now_s, until_s, cutoff_s) = (stored(now), stored(leased_until), due_before.map(stored));
        let res = sqlx::query(
            "INSERT INTO scheduled_job_leases (plugin, job_id, owner, leased_until, last_run_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (plugin, job_id) DO UPDATE SET
                owner = excluded.owner,
                leased_until = excluded.leased_until,
                last_run_at = excluded.last_run_at,
                cut_off_at = NULL
             WHERE scheduled_job_leases.leased_until <= ?5
               AND (?6 IS NULL OR scheduled_job_leases.last_run_at IS NULL OR scheduled_job_leases.last_run_at <= ?6)",
        )
        .bind(plugin)
        .bind(job_id)
        .bind(owner)
        .bind(&until_s)
        .bind(&now_s)
        .bind(&cutoff_s)
        .execute(&self.write)
        .await?;
        Ok(res.rows_affected() > 0)
    }

    /// Acquires the lease for a job owed another run ([`Self::job_cut_off`])
    /// whose plugin was heard from at `seen_at`, after it was cut off.
    pub async fn try_acquire_owed_job(
        &self,
        plugin: &str,
        job_id: &str,
        owner: &str,
        now: DateTime<Utc>,
        leased_until: DateTime<Utc>,
        seen_at: DateTime<Utc>,
    ) -> Result<bool> {
        let res = sqlx::query(
            "UPDATE scheduled_job_leases
             SET owner = ?3, leased_until = ?4, last_run_at = ?5, cut_off_at = NULL
             WHERE plugin = ?1 AND job_id = ?2 AND leased_until <= ?5 AND cut_off_at < ?6",
        )
        .bind(plugin)
        .bind(job_id)
        .bind(owner)
        .bind(stored(leased_until))
        .bind(stored(now))
        .bind(stored(seen_at))
        .execute(&self.write)
        .await?;
        Ok(res.rows_affected() > 0)
    }

    /// Keeps `owner`'s lease until `leased_until`, its run still going.
    pub async fn renew_job_lease(
        &self,
        plugin: &str,
        job_id: &str,
        owner: &str,
        leased_until: DateTime<Utc>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE scheduled_job_leases SET leased_until = ?4
             WHERE plugin = ?1 AND job_id = ?2 AND owner = ?3 AND leased_until <> ''",
        )
        .bind(plugin)
        .bind(job_id)
        .bind(owner)
        .bind(stored(leased_until))
        .execute(&self.write)
        .await?;
        Ok(())
    }

    /// The leases that ran out before `now` with their runs never ended.
    pub async fn lapsed_job_leases(&self, now: DateTime<Utc>) -> Result<Vec<LapsedLease>> {
        let rows: Vec<(String, String, String, String, String)> = sqlx::query_as(
            "SELECT plugin, job_id, owner, last_run_at, leased_until FROM scheduled_job_leases
             WHERE leased_until <> '' AND leased_until <= ? AND last_run_at IS NOT NULL",
        )
        .bind(stored(now))
        .fetch_all(&self.read)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(plugin, job_id, owner, started_at, leased_until)| LapsedLease {
                plugin,
                job_id,
                owner,
                started_at: read(&started_at),
                leased_until: read(&leased_until),
            })
            .collect())
    }

    /// Releases the lease of a run cut off at `at`, not by its own doing:
    /// it's owed another, unless it was cut off `most` times before in a
    /// row. Whether it is; `None` when the lease isn't `owner`'s any more.
    pub async fn job_cut_off(
        &self,
        plugin: &str,
        job_id: &str,
        owner: &str,
        at: DateTime<Utc>,
        most: u32,
    ) -> Result<Option<bool>> {
        Ok(sqlx::query_scalar(
            "UPDATE scheduled_job_leases
             SET leased_until = '',
                 cut_off = CASE WHEN cut_off < ?5 THEN cut_off + 1 ELSE 0 END,
                 cut_off_at = CASE WHEN cut_off < ?5 THEN ?4 END
             WHERE plugin = ?1 AND job_id = ?2 AND owner = ?3 AND leased_until <> ''
             RETURNING cut_off_at IS NOT NULL",
        )
        .bind(plugin)
        .bind(job_id)
        .bind(owner)
        .bind(stored(at))
        .bind(most)
        .fetch_optional(&self.write)
        .await?)
    }

    /// Releases a held lease once a job completes, keeping `last_run_at`
    /// intact so another runner does not re-run the same slot while preventing
    /// clock skew from blocking subsequent due runs or manual triggers.
    pub async fn release_job_lease(&self, plugin: &str, job_id: &str, owner: &str) -> Result<()> {
        sqlx::query(
            "UPDATE scheduled_job_leases
             SET leased_until = '', cut_off = 0
             WHERE plugin = ?1 AND job_id = ?2 AND owner = ?3",
        )
        .bind(plugin)
        .bind(job_id)
        .bind(owner)
        .execute(&self.write)
        .await?;
        Ok(())
    }

    /// Appends one completed job run and trims history to
    /// [`MAX_STORED_RUNS`] and each job's last; its details are the job's only ones kept.
    pub async fn record_job_run(
        &self,
        plugin: &str,
        job_id: &str,
        started_at: DateTime<Utc>,
        finished_at: DateTime<Utc>,
        outcome: &JobOutcome,
    ) -> Result<JobRun> {
        let (start_s, fin_s) = (stored(started_at), stored(finished_at));
        let duration_ms = (finished_at - started_at).num_milliseconds().max(0);
        let details = serde_json::to_string(&outcome.details)?;
        let mut tx = self.write.begin().await?;
        sqlx::query(
            "UPDATE scheduled_job_runs SET details = '[]' WHERE plugin = ?1 AND job_id = ?2 AND details <> '[]'",
        )
        .bind(plugin)
        .bind(job_id)
        .execute(&mut *tx)
        .await?;
        let res = sqlx::query(
            "INSERT INTO scheduled_job_runs
                (plugin, job_id, started_at, finished_at, ok, message, duration_ms, details)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )
        .bind(plugin)
        .bind(job_id)
        .bind(&start_s)
        .bind(&fin_s)
        .bind(i64::from(outcome.ok))
        .bind(&outcome.message)
        .bind(duration_ms)
        .bind(details)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        let id = res.last_insert_rowid();
        let pruned = sqlx::query(
            "DELETE FROM scheduled_job_runs
             WHERE id NOT IN (SELECT id FROM scheduled_job_runs ORDER BY id DESC LIMIT ?1)
             AND id NOT IN (SELECT max(id) FROM scheduled_job_runs GROUP BY plugin, job_id)",
        )
        .bind(MAX_STORED_RUNS)
        .execute(&self.write)
        .await;
        if let Err(e) = pruned {
            tracing::warn!(error = %e, "old job runs aren't pruned: tried again after the next");
        }
        Ok(JobRun {
            id,
            plugin: plugin.to_owned(),
            job_id: job_id.to_owned(),
            started_at,
            finished_at,
            ok: outcome.ok,
            message: outcome.message.clone(),
            duration_ms,
            details: i64::try_from(outcome.details.len()).unwrap_or(i64::MAX),
        })
    }

    /// Recent job runs across all plugins, newest first.
    pub async fn recent_job_runs(&self, limit: i64) -> Result<Vec<JobRun>> {
        let rows: Vec<RunRow> = sqlx::query_as(
            "SELECT id, plugin, job_id, started_at, finished_at, ok, message, duration_ms,
                    json_array_length(details) AS details
             FROM scheduled_job_runs
             ORDER BY id DESC
             LIMIT ?",
        )
        .bind(limit.clamp(1, MAX_STORED_RUNS))
        .fetch_all(&self.read)
        .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// Each job's last run, whenever it was.
    pub async fn last_job_runs(&self) -> Result<Vec<JobRun>> {
        let rows: Vec<RunRow> = sqlx::query_as(
            "SELECT id, plugin, job_id, started_at, finished_at, ok, message, duration_ms,
                    json_array_length(details) AS details
             FROM scheduled_job_runs
             WHERE id IN (SELECT max(id) FROM scheduled_job_runs GROUP BY plugin, job_id)",
        )
        .fetch_all(&self.read)
        .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// The run `id`'s details, a line each: none, of one its job has run
    /// since; `None` when there's no such run.
    pub async fn job_run_details(&self, id: i64) -> Result<Option<Vec<String>>> {
        let kept: Option<String> = sqlx::query_scalar("SELECT details FROM scheduled_job_runs WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.read)
            .await?;
        Ok(kept.map(|lines| serde_json::from_str(&lines)).transpose()?)
    }
}

#[cfg(test)]
mod tests {
    use chrono::Duration;

    use super::*;

    #[tokio::test]
    async fn job_leases_prevent_duplicate_concurrent_or_same_window_runs() {
        let store = Store::in_memory().await.unwrap();
        let t0 = Utc::now();
        let lease_end = t0 + Duration::seconds(60);
        let cutoff = t0 - Duration::seconds(30);

        // Replica A acquires the lease.
        assert!(
            store
                .try_acquire_job_lease("sync-plugin", "rss-sync", "replica-a", t0, lease_end, Some(cutoff))
                .await
                .unwrap()
        );
        // Replica B tries at the same instant -> refused.
        assert!(
            !store
                .try_acquire_job_lease("sync-plugin", "rss-sync", "replica-b", t0, lease_end, Some(cutoff))
                .await
                .unwrap()
        );

        // Replica A finishes and releases the lease.
        store.release_job_lease("sync-plugin", "rss-sync", "replica-a").await.unwrap();

        // Replica B checks 5s later (still inside the 30s interval) -> refused because last_run_at > t2 - 30s.
        let t2 = t0 + Duration::seconds(5);
        assert!(
            !store
                .try_acquire_job_lease(
                    "sync-plugin",
                    "rss-sync",
                    "replica-b",
                    t2,
                    t2 + Duration::seconds(60),
                    Some(t2 - Duration::seconds(30)),
                )
                .await
                .unwrap()
        );

        // Once 35s have elapsed, Replica B acquires it cleanly.
        let t3 = t0 + Duration::seconds(35);
        assert!(
            store
                .try_acquire_job_lease(
                    "sync-plugin",
                    "rss-sync",
                    "replica-b",
                    t3,
                    t3 + Duration::seconds(60),
                    Some(t3 - Duration::seconds(30)),
                )
                .await
                .unwrap()
        );

        // Manual run (due_before = None) while Replica B holds the lease -> refused.
        assert!(
            !store
                .try_acquire_job_lease(
                    "sync-plugin",
                    "rss-sync",
                    "admin",
                    t3 + Duration::seconds(1),
                    t3 + Duration::seconds(61),
                    None
                )
                .await
                .unwrap()
        );
    }

    /// A store where `a` holds `p`'s job `j`, from `at` for a minute.
    async fn held(at: DateTime<Utc>) -> Store {
        let store = Store::in_memory().await.unwrap();
        assert!(store.try_acquire_job_lease("p", "j", "a", at, at + Duration::seconds(60), None).await.unwrap());
        store
    }

    #[tokio::test]
    async fn a_job_cut_off_is_owed_one_run_once_its_plugin_is_heard_from_again() {
        let t = Utc::now();
        let after = |secs| t + Duration::seconds(secs);
        let store = held(t).await;
        let owed = async |seen| store.try_acquire_owed_job("p", "j", "b", after(2), after(62), seen).await.unwrap();
        assert!(!owed(after(2)).await, "still held");
        assert_eq!(store.job_cut_off("p", "j", "a", after(1), 3).await.unwrap(), Some(true));
        assert_eq!(store.job_cut_off("p", "j", "a", after(1), 3).await.unwrap(), None, "counted once");
        assert!(!owed(after(0)).await, "not heard from since");
        assert!(owed(after(2)).await);
        assert!(!owed(after(2)).await, "never twice");
    }

    #[tokio::test]
    async fn a_job_cut_off_too_often_in_a_row_is_owed_nothing_and_one_that_ends_starts_over() {
        let t = Utc::now();
        let until = t + Duration::seconds(60);
        let store = held(t).await;
        let cut = async || store.job_cut_off("p", "j", "a", t, 2).await.unwrap();
        let again = async || assert!(store.try_acquire_job_lease("p", "j", "a", t, until, None).await.unwrap());
        assert_eq!(cut().await, Some(true));
        again().await;
        store.release_job_lease("p", "j", "a").await.unwrap();
        for owed in [true, true, false, true] {
            again().await;
            assert_eq!(cut().await, Some(owed));
        }
    }

    #[tokio::test]
    async fn a_lease_lapses_when_it_is_neither_renewed_nor_released() {
        let t = Utc::now();
        let after = |secs| t + Duration::seconds(secs);
        let store = held(t).await;
        let lapsed = async |at| store.lapsed_job_leases(at).await.unwrap().len();
        assert_eq!((lapsed(after(59)).await, lapsed(after(60)).await), (0, 1));
        store.renew_job_lease("p", "j", "a", after(80)).await.unwrap();
        assert_eq!((lapsed(after(60)).await, lapsed(after(80)).await), (0, 1));
        store.release_job_lease("p", "j", "a").await.unwrap();
        store.renew_job_lease("p", "j", "a", after(90)).await.unwrap();
        assert_eq!(lapsed(after(99)).await, 0, "nothing to renew");
    }

    #[tokio::test]
    async fn job_runs_record_and_list_newest_first() {
        let store = Store::in_memory().await.unwrap();
        let t0 = Utc::now();
        let r1 = store
            .record_job_run("p", "j", t0, t0 + Duration::milliseconds(120), &JobOutcome::ok("ok 1"))
            .await
            .unwrap();
        let r2 = store
            .record_job_run(
                "p",
                "j",
                t0 + Duration::seconds(10),
                t0 + Duration::seconds(11),
                &JobOutcome::failed("boom"),
            )
            .await
            .unwrap();
        assert_eq!(r1.duration_ms, 120);
        assert_eq!(r2.duration_ms, 1000);

        let list = store.recent_job_runs(10).await.unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, r2.id);
        assert!(!list[0].ok);
        assert_eq!(list[1].id, r1.id);
        assert!(list[1].ok);
    }

    /// One run every few seconds would else push out one run hourly, which
    /// then looks never to have run.
    #[tokio::test]
    async fn a_jobs_last_run_is_kept_however_often_others_run() {
        let store = Store::in_memory().await.unwrap();
        let now = Utc::now();
        let ran = async |job: &str, said: &str| {
            store.record_job_run("p", job, now, now, &JobOutcome::ok(said)).await.unwrap();
        };
        ran("hourly", "before").await;
        ran("hourly", "last").await;
        for _ in 0..=MAX_STORED_RUNS {
            ran("often", "again").await;
        }
        let last = store.last_job_runs().await.unwrap();
        let mut last: Vec<_> = last.iter().map(|r| (r.job_id.as_str(), r.message.as_str())).collect();
        last.sort_unstable();
        assert_eq!(last, [("hourly", "last"), ("often", "again")]);
        let kept: i64 =
            sqlx::query_scalar("SELECT count(*) FROM scheduled_job_runs").fetch_one(&store.read).await.unwrap();
        assert_eq!(kept, MAX_STORED_RUNS + 1, "nothing else is");
    }

    #[tokio::test]
    async fn only_a_jobs_last_run_keeps_its_details() {
        let store = Store::in_memory().await.unwrap();
        let now = Utc::now();
        let ran = async |job: &str, lines: &[&str]| {
            let outcome = JobOutcome::ok("2 left").with_details(lines.iter().map(|l| (*l).to_owned()).collect());
            store.record_job_run("p", job, now, now, &outcome).await.unwrap()
        };
        let (first, other) = (ran("j", &["a", "b"]).await, ran("other", &["c"]).await);
        assert_eq!((first.details, store.recent_job_runs(1).await.unwrap()[0].details), (2, 1));
        assert_eq!(store.job_run_details(first.id).await.unwrap().unwrap(), ["a", "b"]);
        let second = ran("j", &["b"]).await;
        assert_eq!(store.job_run_details(first.id).await.unwrap().unwrap(), Vec::<String>::new());
        assert_eq!(store.job_run_details(second.id).await.unwrap().unwrap(), ["b"]);
        assert_eq!(store.job_run_details(other.id).await.unwrap().unwrap(), ["c"]);
        assert_eq!(store.job_run_details(999).await.unwrap(), None);
    }
}
