//! Per-plugin signature verification metadata and UI isolation mode
//! (`default`, `in_app`, or `framed`).
//!
//! Built-in plugins always run in-app. External / WebAssembly plugins resolve
//! their effective UI mode from this table:
//! - `in_app`: admin explicitly enabled in-app rendering
//! - `framed`: admin explicitly forced sandboxed iframe rendering
//! - `default`: `in_app` when signed by a signer the deployment trusts,
//!   `framed` otherwise (the server's `trust` decides)

use chrono::Utc;
use sqlx::FromRow;

use crate::{Result, Store};

/// Admin-chosen UI isolation override for a plugin's screens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UiMode {
    #[default]
    Default,
    InApp,
    Framed,
}

impl UiMode {
    pub fn as_str(self) -> &'static str {
        match self {
            UiMode::Default => "default",
            UiMode::InApp => "in_app",
            UiMode::Framed => "framed",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "in_app" => UiMode::InApp,
            "framed" => UiMode::Framed,
            _ => UiMode::Default,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginTrust {
    pub plugin: String,
    pub signed: bool,
    pub issuer: Option<String>,
    pub identity: Option<String>,
    /// The repository and ref its certificate says it was built from.
    pub source_repository: Option<String>,
    pub source_ref: Option<String>,
    pub digest: Option<String>,
    pub ui_mode: UiMode,
}

/// Who a verified signature says signed: its certificate's issuer and
/// identity, and the repository and ref it was built from, if it says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SignedBy<'a> {
    pub issuer: &'a str,
    pub identity: &'a str,
    pub source_repository: Option<&'a str>,
    pub source_ref: Option<&'a str>,
}

#[derive(FromRow)]
struct Row {
    plugin: String,
    signed: i64,
    issuer: Option<String>,
    identity: Option<String>,
    source_repository: Option<String>,
    source_ref: Option<String>,
    digest: Option<String>,
    ui_mode: String,
}

impl From<Row> for PluginTrust {
    fn from(r: Row) -> Self {
        PluginTrust {
            plugin: r.plugin,
            signed: r.signed != 0,
            issuer: r.issuer,
            identity: r.identity,
            source_repository: r.source_repository,
            source_ref: r.source_ref,
            digest: r.digest,
            ui_mode: UiMode::parse(&r.ui_mode),
        }
    }
}

impl Store {
    pub async fn plugin_trust(&self, plugin: &str) -> Result<Option<PluginTrust>> {
        let row: Option<Row> = sqlx::query_as(
            "SELECT plugin, signed, issuer, identity, source_repository, source_ref, digest, ui_mode FROM plugin_trust WHERE plugin = ?",
        )
        .bind(plugin)
        .fetch_optional(&self.read)
        .await?;
        Ok(row.map(Into::into))
    }

    pub async fn all_plugin_trust(&self) -> Result<Vec<PluginTrust>> {
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT plugin, signed, issuer, identity, source_repository, source_ref, digest, ui_mode FROM plugin_trust ORDER BY plugin",
        )
        .fetch_all(&self.read)
        .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// Records the latest signature verification outcome for `plugin`
    /// (signed when `signer` is given) without clobbering an explicit admin
    /// `ui_mode` choice.
    pub async fn record_plugin_signature(
        &self,
        plugin: &str,
        signer: Option<&SignedBy<'_>>,
        digest: Option<&str>,
    ) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "INSERT INTO plugin_trust
                (plugin, signed, issuer, identity, source_repository, source_ref, digest, ui_mode, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, 'default', ?)
             ON CONFLICT (plugin) DO UPDATE SET
                signed = excluded.signed,
                issuer = excluded.issuer,
                identity = excluded.identity,
                source_repository = excluded.source_repository,
                source_ref = excluded.source_ref,
                digest = excluded.digest,
                updated_at = excluded.updated_at",
        )
        .bind(plugin)
        .bind(i64::from(signer.is_some()))
        .bind(signer.map(|s| s.issuer))
        .bind(signer.map(|s| s.identity))
        .bind(signer.and_then(|s| s.source_repository))
        .bind(signer.and_then(|s| s.source_ref))
        .bind(digest)
        .bind(now)
        .execute(&self.write)
        .await?;
        Ok(())
    }

    /// Sets the admin's UI isolation preference (`default`, `in_app`, or `framed`).
    pub async fn set_plugin_ui_mode(&self, plugin: &str, ui_mode: UiMode) -> Result<PluginTrust> {
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "INSERT INTO plugin_trust (plugin, signed, ui_mode, updated_at)
             VALUES (?, 0, ?, ?)
             ON CONFLICT (plugin) DO UPDATE SET
                ui_mode = excluded.ui_mode,
                updated_at = excluded.updated_at",
        )
        .bind(plugin)
        .bind(ui_mode.as_str())
        .bind(now)
        .execute(&self.write)
        .await?;
        Ok(self.plugin_trust(plugin).await?.expect("row just upserted"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_signature_and_an_admins_choice_are_kept_across_updates() {
        let store = Store::in_memory().await.unwrap();

        store.record_plugin_signature("demo-books", None, None).await.unwrap();
        let t = store.plugin_trust("demo-books").await.unwrap().unwrap();
        assert!(!t.signed);
        assert_eq!(t.ui_mode, UiMode::Default);

        // Signed, with the source its certificate names.
        let signer = SignedBy {
            issuer: "https://issuer.example",
            identity: "https://ci.example/org/repo/.github/workflows/images.yml@refs/heads/main",
            source_repository: Some("https://ci.example/org/repo"),
            source_ref: Some("refs/heads/main"),
        };
        store.record_plugin_signature("requests", Some(&signer), Some("sha256:abc")).await.unwrap();
        let t = store.plugin_trust("requests").await.unwrap().unwrap();
        assert!(t.signed);
        assert_eq!(t.source_repository.as_deref(), Some("https://ci.example/org/repo"));
        assert_eq!(t.source_ref.as_deref(), Some("refs/heads/main"));

        // An admin's choice survives the signature being recorded again.
        let t = store.set_plugin_ui_mode("requests", UiMode::Framed).await.unwrap();
        assert_eq!(t.ui_mode, UiMode::Framed);
        let unsourced = SignedBy { source_repository: None, source_ref: None, ..signer };
        store.record_plugin_signature("requests", Some(&unsourced), None).await.unwrap();
        let t = store.plugin_trust("requests").await.unwrap().unwrap();
        assert_eq!(t.ui_mode, UiMode::Framed);
        assert_eq!(t.source_repository, None, "a signature recorded again replaces its source");

        // And is kept for an unsigned plugin too.
        let t = store.set_plugin_ui_mode("demo-books", UiMode::InApp).await.unwrap();
        assert!(!t.signed);
        assert_eq!(t.ui_mode, UiMode::InApp);
    }
}
