//! The version of what each plugin keeps here, as its manifest numbers it:
//! the newest that has written, and whether what an older one wrote has
//! been brought forward to it.

use chrono::Utc;
use sqlx::FromRow;

use crate::{Result, Store};

/// Where a plugin's data stands.
#[derive(Clone, Debug, PartialEq, Eq, FromRow)]
pub struct DataVersion {
    pub plugin: String,
    /// The newest version that has written here.
    pub version: u32,
    /// The version some of it is still of: none once brought forward.
    pub from_version: Option<u32>,
    /// Why bringing it forward failed last.
    pub problem: Option<String>,
}

impl Store {
    pub async fn data_versions(&self) -> Result<Vec<DataVersion>> {
        Ok(sqlx::query_as("SELECT plugin, version, from_version, problem FROM plugin_data_versions ORDER BY plugin")
            .fetch_all(&self.read)
            .await?)
    }

    /// Says `plugin` now writes `version`: kept as the newest before it
    /// writes any. Answers the version to bring what's here forward from,
    /// if any of it is older.
    pub async fn data_written_as(&self, plugin: &str, version: u32) -> Result<Option<u32>> {
        let read = "SELECT plugin, version, from_version, problem FROM plugin_data_versions WHERE plugin = ?";
        let kept: Option<DataVersion> = sqlx::query_as(read).bind(plugin).fetch_optional(&self.read).await?;
        if kept.as_ref().map_or(0, |k| k.version) >= version {
            return Ok(kept.and_then(|k| k.from_version));
        }
        // Nothing kept, there's nothing to bring forward.
        sqlx::query(
            "INSERT INTO plugin_data_versions (plugin, version, from_version, updated_at)
             VALUES (?1, ?2, CASE WHEN EXISTS (SELECT 1 FROM plugin_data WHERE plugin = ?1) THEN 0 END, ?3)
             ON CONFLICT (plugin) DO UPDATE SET version = excluded.version, updated_at = excluded.updated_at,
               problem = NULL,
               from_version = COALESCE(plugin_data_versions.from_version, plugin_data_versions.version)
             WHERE plugin_data_versions.version < excluded.version",
        )
        .bind(plugin)
        .bind(version)
        .bind(Utc::now())
        .execute(&self.write)
        .await?;
        let kept: Option<DataVersion> = sqlx::query_as(read).bind(plugin).fetch_optional(&self.write).await?;
        Ok(kept.and_then(|k| k.from_version))
    }

    /// Says `plugin` is asked again to bring its data forward to `version`:
    /// why it couldn't before says no more.
    pub async fn data_asked_forward(&self, plugin: &str, version: u32) -> Result<()> {
        sqlx::query("UPDATE plugin_data_versions SET problem = NULL WHERE plugin = ?1 AND version = ?2")
            .bind(plugin)
            .bind(version)
            .execute(&self.write)
            .await?;
        Ok(())
    }

    /// Says how bringing `plugin`'s data forward to `version` went: done, or
    /// why not. Nothing, when a newer one has come since.
    pub async fn data_brought_forward(&self, plugin: &str, version: u32, problem: Option<&str>) -> Result<()> {
        sqlx::query(
            "UPDATE plugin_data_versions
                SET problem = ?3, from_version = CASE WHEN ?3 IS NULL THEN NULL ELSE from_version END, updated_at = ?4
              WHERE plugin = ?1 AND version = ?2",
        )
        .bind(plugin)
        .bind(version)
        .bind(problem)
        .bind(Utc::now())
        .execute(&self.write)
        .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::plugin_data::Scope;

    async fn stands(s: &Store) -> Vec<(u32, Option<u32>, Option<String>)> {
        s.data_versions().await.unwrap().into_iter().map(|d| (d.version, d.from_version, d.problem)).collect()
    }

    #[tokio::test]
    async fn older_data_is_to_be_brought_forward_until_it_has_been() {
        let s = Store::in_memory().await.unwrap();
        assert_eq!(s.data_written_as("songs", 0).await.unwrap(), None);
        assert!(stands(&s).await.is_empty(), "nothing said of a plugin that numbers nothing");

        write(&s).await;
        assert_eq!(s.data_written_as("songs", 2).await.unwrap(), Some(0), "it had documents, of no version");
        s.data_brought_forward("songs", 2, Some("a bad one")).await.unwrap();
        assert_eq!(stands(&s).await, [(2, Some(0), Some("a bad one".into()))]);
        assert_eq!(s.data_written_as("songs", 3).await.unwrap(), Some(0), "still of the oldest there is");
        s.data_brought_forward("songs", 2, None).await.unwrap();
        assert_eq!(s.data_written_as("songs", 3).await.unwrap(), Some(0), "an earlier one's word isn't its");
        s.data_brought_forward("songs", 3, None).await.unwrap();
        assert_eq!(s.data_written_as("songs", 3).await.unwrap(), None);
        assert_eq!(s.data_written_as("songs", 4).await.unwrap(), Some(3));
    }

    #[tokio::test]
    async fn a_plugin_new_here_has_nothing_to_bring_forward() {
        let s = Store::in_memory().await.unwrap();
        assert_eq!(s.data_written_as("songs", 2).await.unwrap(), None);
        assert_eq!(stands(&s).await, [(2, None, None)]);
        write(&s).await;
        s.remember_plugin("songs", "Songs", "http://songs", "{}", &[]).await.unwrap();
        s.forget_plugin("songs").await.unwrap();
        assert!(stands(&s).await.is_empty(), "forgotten with its documents");
    }

    async fn write(s: &Store) {
        let songs = Scope { plugin: "songs", owner: "" };
        s.put_doc(songs, "plays", "one", &json!({}), None).await.unwrap().unwrap();
    }
}
