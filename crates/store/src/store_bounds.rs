//! A plugin's collection kept within the size its manifest gives it
//! (`store_bounds`): what was used longest ago goes first. Only the plugin's
//! own data, never what it keeps for a user.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use chrono::{Duration, Utc};
use palantarr_sdk::sync::Locked as _;

use crate::{Result, Store};

/// The bytes written to each plugin's collection since it was last counted.
pub(crate) type Grown = Arc<Mutex<HashMap<(String, String), u64>>>;

/// How closely a use is noted: a document read all day is written once.
const NOTED_EACH: Duration = Duration::days(1);

impl Store {
    /// Keeps `plugin`'s `collection` within `most` bytes, `wrote` having just
    /// been written to it: how many documents that let go. It's counted once
    /// a tenth of `most` has been written, and left that much room.
    pub async fn keep_within(&self, plugin: &str, collection: &str, most: u64, wrote: u64) -> Result<u64> {
        let of = (plugin.to_owned(), collection.to_owned());
        {
            let mut grown = self.grown.locked();
            // Not counted since the server started: counted now.
            let since = grown.get(&of).map_or(most, |since| since.saturating_add(wrote));
            if since <= most / 10 {
                grown.insert(of, since);
                return Ok(0);
            }
            grown.insert(of, 0);
        }
        let gone = sqlx::query(
            "DELETE FROM plugin_data WHERE rowid IN (
                 SELECT id FROM (
                     SELECT rowid AS id, SUM(octet_length(value)) OVER (
                                ORDER BY MAX(updated_at, COALESCE(used_at, '')) DESC, rowid DESC) AS held
                       FROM plugin_data WHERE plugin = ?1 AND owner = '' AND collection = ?2)
                  WHERE held > ?3)",
        )
        .bind(plugin)
        .bind(collection)
        .bind(i64::try_from(most - most / 10).unwrap_or(i64::MAX))
        .execute(&self.write)
        .await?;
        Ok(gone.rows_affected())
    }

    /// Notes that `plugin`'s document is used, if that isn't noted of the
    /// last day.
    pub async fn used(&self, plugin: &str, collection: &str, key: &str) -> Result<()> {
        let now = Utc::now();
        let of = "plugin = ?1 AND owner = '' AND collection = ?2 AND key = ?3";
        // Read first: a read waits on no writer.
        let long_ago: Option<(i64,)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT 1 FROM plugin_data WHERE {of} AND MAX(updated_at, COALESCE(used_at, '')) < ?4"
        )))
        .bind(plugin)
        .bind(collection)
        .bind(key)
        .bind(now - NOTED_EACH)
        .fetch_optional(&self.read)
        .await?;
        if long_ago.is_some() {
            sqlx::query(sqlx::AssertSqlSafe(format!("UPDATE plugin_data SET used_at = ?4 WHERE {of}")))
                .bind(plugin)
                .bind(collection)
                .bind(key)
                .bind(now)
                .execute(&self.write)
                .await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::plugin_data::Scope;

    const OWN: Scope = Scope { plugin: "titles", owner: "" };
    const ADAS: Scope = Scope { plugin: "titles", owner: "ada" };

    /// Writes `key`, of about 1,000 bytes, as of `days` ago.
    async fn written(s: &Store, of: Scope<'_>, collection: &str, key: &str, days: i64) {
        let text = json!("x".repeat(998)).to_string();
        s.put_text(of, collection, key, &text, Utc::now() - Duration::days(days), None).await.unwrap().unwrap();
    }

    async fn keys(s: &Store, of: Scope<'_>, collection: &str) -> Vec<String> {
        s.docs(of, collection, "", None, 1_000).await.unwrap().into_iter().map(|d| d.key).collect()
    }

    #[tokio::test]
    async fn past_its_size_what_was_used_longest_ago_goes_and_nothing_else_does() {
        let s = Store::in_memory().await.unwrap();
        for n in 0..10 {
            written(&s, OWN, "cache", &format!("k{n}"), 40 - n).await;
            written(&s, OWN, "kept", &format!("k{n}"), 40).await;
            written(&s, ADAS, "cache", &format!("k{n}"), 40).await;
        }
        s.used("titles", "cache", "k0").await.unwrap();
        assert_eq!(s.keep_within("titles", "cache", 5_000, 1_000).await.unwrap(), 6);
        assert_eq!(keys(&s, OWN, "cache").await, ["k0", "k7", "k8", "k9"], "the oldest, but it's used");
        assert_eq!(keys(&s, OWN, "kept").await.len(), 10, "another collection");
        assert_eq!(keys(&s, ADAS, "cache").await.len(), 10, "what's kept for a user");
    }

    #[tokio::test]
    async fn however_much_is_written_it_stays_within_its_size() {
        let s = Store::in_memory().await.unwrap();
        for n in 0..200 {
            written(&s, OWN, "cache", &format!("k{n:03}"), 0).await;
            s.keep_within("titles", "cache", 50_000, 1_000).await.unwrap();
            assert!(keys(&s, OWN, "cache").await.len() <= 50, "{n}");
        }
        let left = keys(&s, OWN, "cache").await;
        assert!(left.len() >= 45 && left.last().unwrap() == "k199", "{left:?}");
    }

    #[tokio::test]
    async fn a_use_is_noted_once_a_day_and_changes_nothing_else() {
        use crate::test_support::{file_store, hold_the_write_lock};
        let (_tmp, s) = file_store().await;
        written(&s, OWN, "cache", "k", 3).await;
        let before = s.doc(OWN, "cache", "k").await.unwrap();
        s.used("titles", "cache", "k").await.unwrap();
        assert_eq!(s.doc(OWN, "cache", "k").await.unwrap(), before);
        let held = hold_the_write_lock(&s).await;
        let again = s.used("titles", "cache", "k");
        palantarr_sdk::testing::comes("noted today: no wait on the writer", again).await.unwrap();
        held.close().await.unwrap();
    }
}
