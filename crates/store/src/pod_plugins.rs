//! Plugins the Kubernetes installer deployed from the app: the image each
//! pod runs and its version, so a restore onto a new cluster deploys them
//! again.

use chrono::Utc;
use sqlx::FromRow;

use crate::{Result, Store};

#[derive(Clone, Debug, PartialEq, Eq, FromRow)]
pub struct PodPlugin {
    pub id: String,
    /// The image its pod runs: pinned by digest when its signature was
    /// verified.
    pub image: String,
    pub version: String,
}

impl Store {
    /// Keeps (or replaces) `plugin`'s install record.
    pub async fn record_pod_plugin(&self, plugin: &PodPlugin) -> Result<()> {
        sqlx::query(
            "INSERT INTO pod_plugins (id, image, version, updated_at) VALUES (?, ?, ?, ?)
             ON CONFLICT (id) DO UPDATE SET
                image = excluded.image,
                version = excluded.version,
                updated_at = excluded.updated_at",
        )
        .bind(&plugin.id)
        .bind(&plugin.image)
        .bind(&plugin.version)
        .bind(Utc::now().to_rfc3339())
        .execute(&self.write)
        .await?;
        Ok(())
    }

    /// Every install record, by id.
    pub async fn pod_plugins(&self) -> Result<Vec<PodPlugin>> {
        Ok(sqlx::query_as("SELECT id, image, version FROM pod_plugins ORDER BY id").fetch_all(&self.read).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_pods_record_is_kept_replaced_and_forgotten_with_its_plugin() {
        let s = Store::in_memory().await.unwrap();
        let record = |version: &str| PodPlugin {
            id: "books".into(),
            image: format!("registry.example.com/books:{version}"),
            version: version.into(),
        };
        s.record_pod_plugin(&record("1.0.0")).await.unwrap();
        s.record_pod_plugin(&record("1.1.0")).await.unwrap();
        assert_eq!(s.pod_plugins().await.unwrap(), [record("1.1.0")]);

        s.forget_plugin("books").await.unwrap();
        assert!(s.pod_plugins().await.unwrap().is_empty());
    }
}
