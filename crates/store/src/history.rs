//! Whether a server followed is still the one it was. Each time a store
//! opens it begins a run: a random id, and where its changes had got to
//! (`seq`). A follower keeps the runs it last saw there, and reads from
//! them what the two still have in common: a server put back from a
//! backup, begun again, or short of its last writes after a power cut has
//! gone another way from there on, though its numbers go on alike.

use serde::{Deserialize, Serialize};

use crate::{Result, Store, sync::Followed};

/// The runs remembered: a follower away for more reads everything again.
const RUNS: i64 = 200;

/// A store's changes from one opening to the next.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    /// Random, and in no other store but a copy of this one.
    pub id: String,
    /// The `seq` of the last change before it.
    pub first: i64,
}

/// How far two lists of a server's runs, each in order, tell of the same
/// changes: up to where the last run in both ended, in whichever ended it
/// first. None in common, nowhere.
pub fn in_common(ours: &[Run], theirs: &[Run]) -> i64 {
    let shared = ours.iter().enumerate().rev().find_map(|(i, run)| {
        let there = theirs.iter().position(|t| t == run)?;
        Some((ours.get(i + 1), theirs.get(there + 1)))
    });
    match shared {
        Some((ours, theirs)) => ours.into_iter().chain(theirs).map(|next| next.first).min().unwrap_or(i64::MAX),
        None => 0,
    }
}

impl Store {
    /// Begins a run, as the store opens.
    pub(crate) async fn begin_run(&self) -> Result<()> {
        sqlx::query(
            "INSERT INTO store_runs (id, first) VALUES (lower(hex(randomblob(16))),
                COALESCE((SELECT seq FROM sqlite_sequence WHERE name = 'plugin_data_changes'), 0))",
        )
        .execute(&self.write)
        .await?;
        sqlx::query("DELETE FROM store_runs WHERE n <= (SELECT MAX(n) FROM store_runs) - ?")
            .bind(RUNS)
            .execute(&self.write)
            .await?;
        Ok(())
    }

    /// This store's runs, in order: the last is the one it's in.
    pub async fn runs(&self) -> Result<Vec<Run>> {
        let rows: Vec<(String, i64)> =
            sqlx::query_as("SELECT id, first FROM store_runs ORDER BY n").fetch_all(&self.read).await?;
        Ok(rows.into_iter().map(|(id, first)| Run { id, first }).collect())
    }

    /// The runs `server` had when last pulled from for `owner`.
    pub async fn sync_runs(&self, server: &str, owner: &str) -> Result<Vec<Run>> {
        let row: Option<(String,)> = sqlx::query_as("SELECT runs FROM sync_cursors WHERE server = ? AND owner = ?")
            .bind(server)
            .bind(owner)
            .fetch_optional(&self.read)
            .await?;
        Ok(row.map(|(runs,)| serde_json::from_str(&runs)).transpose()?.unwrap_or_default())
    }

    /// Keeps the `runs` `server` has now. Of its changes, those up to
    /// `common` are the ones pulled before; given it, everything is pulled
    /// and sent again, and what was in step is only so once met there.
    pub async fn set_sync_runs(&self, server: &str, owner: &str, runs: &[Run], common: Option<i64>) -> Result<()> {
        let mut tx = self.write.begin().await?;
        sqlx::query(
            "INSERT INTO sync_cursors (server, owner, pulled, pushed, runs) VALUES (?, ?, 0, 0, ?)
             ON CONFLICT (server, owner) DO UPDATE SET runs = excluded.runs",
        )
        .bind(server)
        .bind(owner)
        .bind(serde_json::to_string(runs)?)
        .execute(&mut *tx)
        .await?;
        if let Some(common) = common {
            // Gone another way again before it was all read: the less.
            sqlx::query(
                "UPDATE sync_cursors SET pulled = 0, pushed = 0, common = MIN(COALESCE(common, ?1), ?1)
                 WHERE server = ?2 AND owner = ?3",
            )
            .bind(common)
            .bind(server)
            .bind(owner)
            .execute(&mut *tx)
            .await?;
            sqlx::query("UPDATE sync_bases SET unmet = 1 WHERE server = ? AND owner = ?")
                .bind(server)
                .bind(owner)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Notes that `server` has what's in step for a document by its change
    /// `seq`, or did by then; one it was `sent`, that its changes have got
    /// that far.
    pub async fn sync_seen_at(&self, f: Followed<'_>, seq: i64, sent: bool) -> Result<()> {
        let mut tx = self.write.begin().await?;
        if sent {
            sqlx::query("UPDATE sync_cursors SET sent = MAX(sent, ?) WHERE server = ? AND owner = ?")
                .bind(seq)
                .bind(f.server)
                .bind(f.scope.owner)
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query(
            "UPDATE sync_bases SET remote_seq = ?, unmet = 0
             WHERE server = ? AND plugin = ? AND owner = ? AND collection = ? AND key = ?",
        )
        .bind(seq)
        .bind(f.server)
        .bind(f.scope.plugin)
        .bind(f.scope.owner)
        .bind(f.collection)
        .bind(f.key)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// For a document in step before `server` went another way, and not met
    /// there since: the `seq` it was in step by, where known.
    pub async fn sync_unmet(&self, f: Followed<'_>) -> Result<Option<Option<i64>>> {
        let row: Option<(Option<i64>, bool)> = self.sync_base_row("remote_seq, unmet", f).await?;
        Ok(row.and_then(|(seq, unmet)| unmet.then_some(seq)))
    }

    /// Everything `server` has was read again: what wasn't met isn't there,
    /// and is new to it.
    pub async fn sync_all_met(&self, server: &str, owner: &str) -> Result<()> {
        let mut tx = self.write.begin().await?;
        for sql in [
            "DELETE FROM sync_bases WHERE server = ? AND owner = ? AND unmet",
            "UPDATE sync_cursors SET common = NULL WHERE server = ? AND owner = ?",
        ] {
            sqlx::query(sql).bind(server).bind(owner).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runs(of: &[(&str, i64)]) -> Vec<Run> {
        of.iter().map(|(id, first)| Run { id: (*id).into(), first: *first }).collect()
    }

    #[test]
    fn what_two_histories_have_in_common_ends_where_either_left_the_other() {
        let ours = runs(&[("a", 0), ("b", 10)]);
        for (theirs, common) in [
            (runs(&[("a", 0), ("b", 10)]), i64::MAX),
            // Started again, then twice.
            (runs(&[("a", 0), ("b", 10), ("c", 15)]), 15),
            (runs(&[("a", 0), ("b", 10), ("c", 15), ("d", 20)]), 15),
            // Put back from a backup made in the last run, and in the first.
            (runs(&[("a", 0), ("b", 10), ("x", 12)]), 12),
            (runs(&[("a", 0), ("x", 5), ("y", 30)]), 5),
            (runs(&[("a", 0), ("x", 12)]), 10),
            // Another altogether, or one that says nothing.
            (runs(&[("x", 0)]), 0),
            (vec![], 0),
        ] {
            assert_eq!(in_common(&ours, &theirs), common, "{theirs:?}");
        }
        assert_eq!(in_common(&[], &ours), 0);
    }

    #[tokio::test]
    async fn a_store_begins_a_run_each_time_it_opens() {
        let dir = palantarr_sdk::testing::TempDir::new("runs");
        let scope = crate::plugin_data::Scope { plugin: "notes", owner: "ada" };
        for n in 0..3 {
            let s = Store::open(dir.path()).await.unwrap();
            let runs = s.runs().await.unwrap();
            assert_eq!(runs.len(), n + 1);
            assert_eq!(runs[n].first, i64::try_from(n).unwrap(), "after the changes before it");
            s.put_doc(scope, "n", "a", &serde_json::json!(n), None).await.unwrap().unwrap();
            s.close().await;
        }
    }
}
