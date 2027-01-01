//! Persisted admin overrides for inter-plugin capability grants.

use chrono::Utc;
use sqlx::FromRow;

use crate::{Result, Store};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapabilityGrant {
    pub consumer: String,
    pub capability: String,
    pub approved: bool,
    pub updated_at: String,
    /// For a program (`runs.<program>`), what it was approved as.
    pub program: Option<ProgramApproval>,
}

/// A program as an admin approved it: where it is on this machine, and the
/// SHA-256 (hex) of the file and of its declaration then.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgramApproval {
    pub path: String,
    pub sha256: String,
    pub declared: String,
}

#[derive(FromRow)]
struct Row {
    consumer: String,
    capability: String,
    approved: i64,
    updated_at: String,
    program_path: Option<String>,
    program_sha256: Option<String>,
    declared_sha256: Option<String>,
}

impl From<Row> for CapabilityGrant {
    fn from(r: Row) -> Self {
        let program = match (r.program_path, r.program_sha256, r.declared_sha256) {
            (Some(path), Some(sha256), Some(declared)) => Some(ProgramApproval { path, sha256, declared }),
            _ => None,
        };
        CapabilityGrant {
            consumer: r.consumer,
            capability: r.capability,
            approved: r.approved != 0,
            updated_at: r.updated_at,
            program,
        }
    }
}

/// A grant's every column, from its table (sqlx takes a static query).
macro_rules! select_grants {
    ($rest:literal) => {
        concat!(
            "SELECT consumer, capability, approved, updated_at, program_path, program_sha256, declared_sha256
             FROM plugin_capability_grants ",
            $rest
        )
    };
}

impl Store {
    /// Returns the explicit admin decision for `(consumer, capability)`, or
    /// `None` if no override has been saved (fall back to server policy).
    pub async fn capability_grant(&self, consumer: &str, capability: &str) -> Result<Option<bool>> {
        let row: Option<(i64,)> =
            sqlx::query_as("SELECT approved FROM plugin_capability_grants WHERE consumer = ? AND capability = ?")
                .bind(consumer)
                .bind(capability)
                .fetch_optional(&self.read)
                .await?;
        Ok(row.map(|(v,)| v != 0))
    }

    /// Returns every explicit admin grant decision, ordered by `(consumer, capability)`.
    pub async fn all_capability_grants(&self) -> Result<Vec<CapabilityGrant>> {
        let rows: Vec<Row> =
            sqlx::query_as(select_grants!("ORDER BY consumer, capability")).fetch_all(&self.read).await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// The decision for `(consumer, capability)` with what a program was
    /// approved as; `None` if there's none.
    pub async fn grant(&self, consumer: &str, capability: &str) -> Result<Option<CapabilityGrant>> {
        let row: Option<Row> = sqlx::query_as(select_grants!("WHERE consumer = ? AND capability = ?"))
            .bind(consumer)
            .bind(capability)
            .fetch_optional(&self.read)
            .await?;
        Ok(row.map(Into::into))
    }

    /// Approves `consumer`'s program grant `capability` as `program`, over
    /// whatever it was approved as before.
    pub async fn approve_program(&self, consumer: &str, capability: &str, program: &ProgramApproval) -> Result<()> {
        sqlx::query(
            "INSERT INTO plugin_capability_grants
                (consumer, capability, approved, updated_at, program_path, program_sha256, declared_sha256)
             VALUES (?, ?, 1, ?, ?, ?, ?)
             ON CONFLICT (consumer, capability) DO UPDATE SET
                approved = 1,
                updated_at = excluded.updated_at,
                program_path = excluded.program_path,
                program_sha256 = excluded.program_sha256,
                declared_sha256 = excluded.declared_sha256",
        )
        .bind(consumer)
        .bind(capability)
        .bind(Utc::now().to_rfc3339())
        .bind(&program.path)
        .bind(&program.sha256)
        .bind(&program.declared)
        .execute(&self.write)
        .await?;
        Ok(())
    }

    /// Sets or clears an explicit admin grant decision for `(consumer, capability)`.
    pub async fn set_capability_grant(&self, consumer: &str, capability: &str, approved: Option<bool>) -> Result<()> {
        match approved {
            Some(allow) => {
                let now = Utc::now().to_rfc3339();
                sqlx::query(
                    "INSERT INTO plugin_capability_grants (consumer, capability, approved, updated_at)
                     VALUES (?, ?, ?, ?)
                     ON CONFLICT (consumer, capability) DO UPDATE SET
                        approved = excluded.approved,
                        updated_at = excluded.updated_at",
                )
                .bind(consumer)
                .bind(capability)
                .bind(i64::from(allow))
                .bind(now)
                .execute(&self.write)
                .await?;
            }
            None => {
                sqlx::query("DELETE FROM plugin_capability_grants WHERE consumer = ? AND capability = ?")
                    .bind(consumer)
                    .bind(capability)
                    .execute(&self.write)
                    .await?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn capability_grants_round_trip_and_clear() {
        let store = Store::in_memory().await.unwrap();
        assert_eq!(store.capability_grant("media-mgr", "indexer.search").await.unwrap(), None);

        store.set_capability_grant("media-mgr", "indexer.search", Some(true)).await.unwrap();
        assert_eq!(store.capability_grant("media-mgr", "indexer.search").await.unwrap(), Some(true));

        store.set_capability_grant("media-mgr", "indexer.search", Some(false)).await.unwrap();
        assert_eq!(store.capability_grant("media-mgr", "indexer.search").await.unwrap(), Some(false));

        let all = store.all_capability_grants().await.unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].consumer, "media-mgr");
        assert_eq!(all[0].capability, "indexer.search");
        assert!(!all[0].approved);

        store.set_capability_grant("media-mgr", "indexer.search", None).await.unwrap();
        assert_eq!(store.capability_grant("media-mgr", "indexer.search").await.unwrap(), None);
        assert!(store.all_capability_grants().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_program_is_approved_as_it_was_found_and_revoked_keeping_it() {
        let store = Store::in_memory().await.unwrap();
        let tool = |path: &str| ProgramApproval { path: path.into(), sha256: "f".repeat(64), declared: "d".into() };
        store.approve_program("fetcher", "runs.tool", &tool("/opt/tool")).await.unwrap();
        let g = store.grant("fetcher", "runs.tool").await.unwrap().unwrap();
        assert!(g.approved);
        assert_eq!(g.program, Some(tool("/opt/tool")));
        store.approve_program("fetcher", "runs.tool", &tool("/usr/bin/tool")).await.unwrap();
        assert_eq!(store.grant("fetcher", "runs.tool").await.unwrap().unwrap().program, Some(tool("/usr/bin/tool")));
        store.set_capability_grant("fetcher", "runs.tool", Some(false)).await.unwrap();
        let revoked = store.grant("fetcher", "runs.tool").await.unwrap().unwrap();
        assert!(!revoked.approved);
        assert_eq!(revoked.program, Some(tool("/usr/bin/tool")));
        assert_eq!(store.all_capability_grants().await.unwrap(), vec![revoked]);
        assert_eq!(store.grant("fetcher", "runs.other").await.unwrap(), None);
    }
}
