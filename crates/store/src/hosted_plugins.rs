//! In-process (WebAssembly) plugins installed from the app: where each
//! module came from and its hash, so a module missing from disk (a backup
//! restored onto a fresh volume) can be fetched again and checked.

use chrono::Utc;
use sqlx::FromRow;

use crate::{Result, Store};

#[derive(Clone, Debug, PartialEq, Eq, FromRow)]
pub struct HostedPlugin {
    pub id: String,
    /// Where its module is fetched from: a file, a URL or an OCI reference.
    pub source: String,
    /// The module's SHA-256, hex.
    pub sha256: String,
    /// Who installed it (`ui`, `declarative`).
    pub managed_by: String,
}

impl Store {
    /// Keeps (or replaces) `plugin`'s install record.
    pub async fn record_hosted_plugin(&self, plugin: &HostedPlugin) -> Result<()> {
        sqlx::query(
            "INSERT INTO hosted_plugins (id, source, sha256, managed_by, updated_at) VALUES (?, ?, ?, ?, ?)
             ON CONFLICT (id) DO UPDATE SET
                source = excluded.source,
                sha256 = excluded.sha256,
                managed_by = excluded.managed_by,
                updated_at = excluded.updated_at",
        )
        .bind(&plugin.id)
        .bind(&plugin.source)
        .bind(&plugin.sha256)
        .bind(&plugin.managed_by)
        .bind(Utc::now().to_rfc3339())
        .execute(&self.write)
        .await?;
        Ok(())
    }

    /// Every install record, by id.
    pub async fn hosted_plugins(&self) -> Result<Vec<HostedPlugin>> {
        Ok(sqlx::query_as("SELECT id, source, sha256, managed_by FROM hosted_plugins ORDER BY id")
            .fetch_all(&self.read)
            .await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn an_install_record_is_kept_replaced_and_forgotten_with_its_plugin() {
        let s = Store::in_memory().await.unwrap();
        let record = |sha: &str| HostedPlugin {
            id: "books".into(),
            source: "https://example.test/books.wasm".into(),
            sha256: sha.into(),
            managed_by: "ui".into(),
        };
        s.record_hosted_plugin(&record("aa")).await.unwrap();
        s.record_hosted_plugin(&record("bb")).await.unwrap();
        assert_eq!(s.hosted_plugins().await.unwrap(), [record("bb")]);

        s.forget_plugin("books").await.unwrap();
        assert!(s.hosted_plugins().await.unwrap().is_empty());
    }
}
