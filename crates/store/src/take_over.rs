//! One plugin taking over what another kept: its documents, its own and its
//! users', and their files, all at once or not at all.

use chrono::Utc;

use crate::{Result, Store};

/// Why nothing moved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CantTakeOver {
    /// Both keep a document of one name: `<collection>/<key>`.
    Both(String),
    /// What's kept is of this version, newer than the one taking it reads.
    Newer(u32),
}

impl Store {
    /// How many documents `plugin` keeps, its own and its users'.
    pub async fn documents_kept(&self, plugin: &str) -> Result<u64> {
        let n: i64 = sqlx::query_scalar("SELECT count(*) FROM plugin_data WHERE plugin = ?")
            .bind(plugin)
            .fetch_one(&self.read)
            .await?;
        Ok(n.unsigned_abs())
    }

    /// Gives `to`, another plugin, whose data is of `version`, all that
    /// `from` keeps: how many documents. Who follows this server hears of
    /// each as deleted there and written here. All of it is `to`'s to bring
    /// forward, of whatever version, so it hears of it too.
    pub async fn take_over(
        &self,
        from: &str,
        to: &str,
        version: u32,
    ) -> Result<std::result::Result<u64, CantTakeOver>> {
        let mut tx = self.write.begin().await?;
        // A write first: a read first would let another writer in between.
        sqlx::query("UPDATE user_files SET plugin = plugin WHERE plugin = ?").bind(from).execute(&mut *tx).await?;
        let written: Option<u32> = sqlx::query_scalar("SELECT version FROM plugin_data_versions WHERE plugin = ?")
            .bind(from)
            .fetch_optional(&mut *tx)
            .await?;
        if let Some(newer) = written.filter(|w| *w > version) {
            return Ok(Err(CantTakeOver::Newer(newer)));
        }
        let both: Option<String> = sqlx::query_scalar(
            "SELECT theirs.collection || '/' || theirs.key FROM plugin_data theirs
               JOIN plugin_data ours USING (owner, collection, key)
              WHERE theirs.plugin = ?1 AND ours.plugin = ?2 LIMIT 1",
        )
        .bind(from)
        .bind(to)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(both) = both {
            return Ok(Err(CantTakeOver::Both(both)));
        }
        // One deleted here before goes on from there, as any written again.
        let moved = sqlx::query(
            "INSERT INTO plugin_data (plugin, owner, collection, key, value, version, updated_at)
             SELECT ?2, d.owner, d.collection, d.key, d.value,
                    MAX(d.version, COALESCE((SELECT c.version + 1 FROM plugin_data_changes c
                      WHERE c.plugin = ?2 AND c.owner = d.owner AND c.collection = d.collection AND c.key = d.key), 0)),
                    d.updated_at
               FROM plugin_data d WHERE d.plugin = ?1",
        )
        .bind(from)
        .bind(to)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        sqlx::query(
            "INSERT INTO plugin_data_versions (plugin, version, from_version, updated_at)
             SELECT ?2, ?3, COALESCE(
               (SELECT COALESCE(from_version, version) FROM plugin_data_versions WHERE plugin = ?1), 0), ?4
              WHERE true
             ON CONFLICT (plugin) DO UPDATE SET updated_at = excluded.updated_at, problem = NULL,
               from_version = MIN(excluded.from_version,
                                  COALESCE(plugin_data_versions.from_version, excluded.from_version))",
        )
        .bind(from)
        .bind(to)
        .bind(version)
        .bind(Utc::now())
        .execute(&mut *tx)
        .await?;
        for sql in [
            "INSERT OR IGNORE INTO user_files (plugin, owner, sha256, size, seen_at)
             SELECT ?2, owner, sha256, size, seen_at FROM user_files WHERE plugin = ?1",
            "DELETE FROM user_files WHERE plugin = ?1",
            "DELETE FROM plugin_data WHERE plugin = ?1",
            "DELETE FROM plugin_data_versions WHERE plugin = ?1",
        ] {
            sqlx::query(sql).bind(from).bind(to).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok(Ok(moved))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::plugin_data::Scope;

    async fn put(s: &Store, plugin: &str, owner: &str, key: &str, value: Value) {
        s.put_doc(Scope { plugin, owner }, "plays", key, &value, None).await.unwrap().unwrap();
    }

    async fn doc(s: &Store, plugin: &str, owner: &str, key: &str) -> Option<(Value, i64)> {
        let d = s.doc(Scope { plugin, owner }, "plays", key).await.unwrap()?;
        Some((d.value, d.version))
    }

    #[tokio::test]
    async fn everything_moves_and_whoever_follows_hears_of_it() {
        let s = Store::in_memory().await.unwrap();
        put(&s, "old", "", "all", json!(1)).await;
        put(&s, "old", "ada", "one", json!({ "n": 1 })).await;
        put(&s, "old", "ada", "one", json!({ "n": 2 })).await;
        assert_eq!(s.documents_kept("old").await.unwrap(), 2);
        assert_eq!(s.take_over("old", "new", 0).await.unwrap(), Ok(2));
        assert_eq!(doc(&s, "new", "", "all").await, Some((json!(1), 1)));
        assert_eq!(doc(&s, "new", "ada", "one").await, Some((json!({ "n": 2 }), 2)));
        assert_eq!(s.documents_kept("old").await.unwrap(), 0);
        let changes: Vec<(String, bool)> =
            sqlx::query_as("SELECT plugin, deleted FROM plugin_data_changes WHERE owner = 'ada' ORDER BY plugin")
                .fetch_all(&s.read)
                .await
                .unwrap();
        assert_eq!(changes, [("new".into(), false), ("old".into(), true)]);
    }

    #[tokio::test]
    async fn a_document_both_keep_stops_it_whole() {
        let s = Store::in_memory().await.unwrap();
        for key in ["a", "b"] {
            put(&s, "old", "ada", key, json!("old")).await;
        }
        put(&s, "new", "ada", "b", json!("new")).await;
        assert_eq!(s.take_over("old", "new", 0).await.unwrap(), Err(CantTakeOver::Both("plays/b".into())));
        assert_eq!(s.documents_kept("old").await.unwrap(), 2);
        assert_eq!(doc(&s, "new", "ada", "b").await.unwrap().0, json!("new"));
        assert_eq!(doc(&s, "new", "ada", "a").await, None);
    }

    #[tokio::test]
    async fn all_of_it_is_to_be_brought_forward_and_none_newer_is_taken() {
        let s = Store::in_memory().await.unwrap();
        let from = async || {
            s.data_versions().await.unwrap().into_iter().map(|d| (d.plugin, d.from_version)).collect::<Vec<_>>()
        };
        s.data_written_as("old", 2).await.unwrap();
        put(&s, "old", "", "a", json!(1)).await;
        s.data_written_as("new", 4).await.unwrap();
        s.take_over("old", "new", 4).await.unwrap().unwrap();
        assert_eq!(from().await, [("new".to_owned(), Some(2))]);
        s.data_brought_forward("new", 4, None).await.unwrap();
        s.data_written_as("same", 4).await.unwrap();
        put(&s, "same", "", "b", json!(1)).await;
        s.take_over("same", "new", 4).await.unwrap().unwrap();
        assert_eq!(from().await, [("new".to_owned(), Some(4))], "of its own version: told all the same");
        s.data_written_as("newer", 5).await.unwrap();
        put(&s, "newer", "", "c", json!(1)).await;
        assert_eq!(s.take_over("newer", "new", 4).await.unwrap(), Err(CantTakeOver::Newer(5)));
        assert_eq!(s.documents_kept("newer").await.unwrap(), 1);
    }

    #[tokio::test]
    async fn one_deleted_here_before_goes_on_from_there() {
        let s = Store::in_memory().await.unwrap();
        let ours = Scope { plugin: "new", owner: "ada" };
        put(&s, "new", "ada", "a", json!(1)).await;
        put(&s, "new", "ada", "a", json!(2)).await;
        s.delete_doc(ours, "plays", "a", None).await.unwrap().unwrap();
        put(&s, "old", "ada", "a", json!("theirs")).await;
        s.take_over("old", "new", 0).await.unwrap().unwrap();
        assert_eq!(doc(&s, "new", "ada", "a").await, Some((json!("theirs"), 4)), "no version seen twice");
    }
}
