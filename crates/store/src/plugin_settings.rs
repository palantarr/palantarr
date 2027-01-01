//! What an admin stored for plugins' settings. A secret arrives sealed
//! (encrypted by the server) and is kept that way.

use chrono::Utc;
use sqlx::FromRow;

use crate::{Result, Store};

#[derive(Clone, Debug, PartialEq, Eq, FromRow)]
pub struct StoredSetting {
    pub id: String,
    /// The value's JSON, or for a secret, the sealed text.
    pub value: String,
    pub secret: bool,
}

/// A change to one setting: a new value (JSON, or sealed if `secret`), or
/// none (cleared).
pub enum SettingChange<'a> {
    Set { id: &'a str, value: String, secret: bool },
    Clear { id: &'a str },
}

impl Store {
    pub async fn plugin_settings(&self, plugin: &str) -> Result<Vec<StoredSetting>> {
        Ok(sqlx::query_as("SELECT id, value, secret FROM plugin_settings WHERE plugin = ? ORDER BY id")
            .bind(plugin)
            .fetch_all(&self.read)
            .await?)
    }

    /// Every stored secret, by plugin: for sealing them again under a new key.
    pub async fn secret_settings(&self) -> Result<Vec<(String, StoredSetting)>> {
        let rows: Vec<(String, String, String)> =
            sqlx::query_as("SELECT plugin, id, value FROM plugin_settings WHERE secret = 1 ORDER BY plugin, id")
                .fetch_all(&self.read)
                .await?;
        Ok(rows.into_iter().map(|(plugin, id, value)| (plugin, StoredSetting { id, value, secret: true })).collect())
    }

    /// The version of a plugin's stored settings: 0 until any are stored.
    pub async fn plugin_settings_version(&self, plugin: &str) -> Result<u64> {
        let v: Option<(i64,)> = sqlx::query_as("SELECT version FROM plugin_settings_version WHERE plugin = ?")
            .bind(plugin)
            .fetch_optional(&self.read)
            .await?;
        Ok(v.map_or(0, |(v,)| v as u64))
    }

    /// Applies `changes` together, and returns the new version.
    pub async fn change_plugin_settings(&self, plugin: &str, changes: &[SettingChange<'_>]) -> Result<u64> {
        let mut tx = self.write.begin().await?;
        let now = Utc::now();
        for c in changes {
            match c {
                SettingChange::Set { id, value, secret } => {
                    sqlx::query(
                        "INSERT INTO plugin_settings (plugin, id, value, secret, updated_at) VALUES (?, ?, ?, ?, ?)
                         ON CONFLICT (plugin, id) DO UPDATE SET
                            value = excluded.value, secret = excluded.secret, updated_at = excluded.updated_at",
                    )
                    .bind(plugin)
                    .bind(id)
                    .bind(value)
                    .bind(secret)
                    .bind(now)
                    .execute(&mut *tx)
                    .await?;
                }
                SettingChange::Clear { id } => {
                    sqlx::query("DELETE FROM plugin_settings WHERE plugin = ? AND id = ?")
                        .bind(plugin)
                        .bind(id)
                        .execute(&mut *tx)
                        .await?;
                }
            }
        }
        let (version,): (i64,) = sqlx::query_as(
            "INSERT INTO plugin_settings_version (plugin, version) VALUES (?, 1)
             ON CONFLICT (plugin) DO UPDATE SET version = plugin_settings_version.version + 1
             RETURNING version",
        )
        .bind(plugin)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(version as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn settings_change_together_and_count_versions() {
        let s = Store::in_memory().await.unwrap();
        assert_eq!(s.plugin_settings_version("acme").await.unwrap(), 0);
        let v = s
            .change_plugin_settings(
                "acme",
                &[
                    SettingChange::Set { id: "url", value: "\"http://acme:8080\"".into(), secret: false },
                    SettingChange::Set { id: "apiKey", value: "sealed".into(), secret: true },
                ],
            )
            .await
            .unwrap();
        assert_eq!(v, 1);
        let stored = s.plugin_settings("acme").await.unwrap();
        assert_eq!(
            stored.iter().map(|x| (x.id.as_str(), x.secret)).collect::<Vec<_>>(),
            [("apiKey", true), ("url", false)]
        );
        assert_eq!(s.change_plugin_settings("acme", &[SettingChange::Clear { id: "url" }]).await.unwrap(), 2);
        assert_eq!(s.plugin_settings("acme").await.unwrap().len(), 1);
        assert!(s.plugin_settings("other").await.unwrap().is_empty());
    }
}
