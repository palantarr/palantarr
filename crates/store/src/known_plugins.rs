//! Every plugin that has registered, and the Doctor checks it brought, kept
//! until an admin forgets it.

use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::{LAST_SEEN_RESOLUTION, Result, Store};

#[derive(Clone, Debug, PartialEq, Eq, FromRow)]
pub struct KnownPlugin {
    pub id: String,
    pub name: String,
    pub url: String,
    /// Its manifest when it last registered (JSON).
    pub manifest: Option<String>,
    pub first_seen: DateTime<Utc>,
    pub last_seen: DateTime<Utc>,
    /// palantarr installed it (see [`Store::bind_plugin`]).
    pub installed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, FromRow)]
pub struct CheckKey {
    pub key: String,
    pub plugin: String,
    pub label: String,
}

/// What's kept of a plugin's install, by its id.
const INSTALLED: &[&str] = &[
    "DELETE FROM plugin_capability_grants WHERE consumer = ?",
    "DELETE FROM plugin_settings WHERE plugin = ?",
    "DELETE FROM plugin_settings_version WHERE plugin = ?",
    "DELETE FROM plugin_accounts WHERE plugin = ?",
    "DELETE FROM plugin_trust WHERE plugin = ?",
    "DELETE FROM hosted_plugins WHERE id = ?",
    "DELETE FROM pod_plugins WHERE id = ?",
    "DELETE FROM scheduled_job_leases WHERE plugin = ?",
    "DELETE FROM scheduled_job_runs WHERE plugin = ?",
];
/// And its documents. Forgotten here, not deleted by its users: nothing to
/// send on.
const DOCUMENTS: &[&str] = &[
    "DELETE FROM plugin_data WHERE plugin = ?",
    "DELETE FROM plugin_data_changes WHERE plugin = ?",
    "DELETE FROM plugin_data_versions WHERE plugin = ?",
    "DELETE FROM sync_bases WHERE plugin = ?",
];

impl Store {
    /// Records that a plugin registered, with its manifest (JSON) and the
    /// checks it brings now: its earlier ones it no longer brings are
    /// dropped. One transaction. An installed plugin's URL stays its
    /// binding's. A heartbeat that changes nothing, within
    /// [`LAST_SEEN_RESOLUTION`] of the last one kept, writes nothing.
    pub async fn remember_plugin(
        &self,
        id: &str,
        name: &str,
        url: &str,
        manifest: &str,
        checks: &[(String, String)],
    ) -> Result<()> {
        let now = Utc::now();
        if self.remembered_as(id, name, url, manifest, checks, now).await? {
            return Ok(());
        }
        let mut tx = self.write.begin().await?;
        sqlx::query(
            "INSERT INTO known_plugins (id, name, url, manifest, first_seen, last_seen) VALUES (?1, ?2, ?3, ?4, ?5, ?5)
             ON CONFLICT (id) DO UPDATE SET name = excluded.name,
               url = CASE WHEN known_plugins.installed THEN known_plugins.url ELSE excluded.url END,
               manifest = excluded.manifest, last_seen = excluded.last_seen",
        )
        .bind(id)
        .bind(name)
        .bind(url)
        .bind(manifest)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM doctor_checks WHERE plugin = ?").bind(id).execute(&mut *tx).await?;
        for (key, label) in checks {
            sqlx::query("INSERT INTO doctor_checks (key, plugin, label) VALUES (?, ?, ?)")
                .bind(key)
                .bind(id)
                .bind(label)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Whether `id` is kept as it would be written, and seen recently enough.
    async fn remembered_as(
        &self,
        id: &str,
        name: &str,
        url: &str,
        manifest: &str,
        checks: &[(String, String)],
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let kept: Option<KnownPlugin> = sqlx::query_as(
            "SELECT id, name, url, manifest, first_seen, last_seen, installed FROM known_plugins WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.read)
        .await?;
        let Some(kept) = kept else { return Ok(false) };
        if kept.name != name
            || (kept.url != url && !kept.installed)
            || kept.manifest.as_deref() != Some(manifest)
            || now - kept.last_seen >= LAST_SEEN_RESOLUTION
        {
            return Ok(false);
        }
        let kept_checks: Vec<(String, String)> =
            sqlx::query_as("SELECT key, label FROM doctor_checks WHERE plugin = ? ORDER BY key")
                .bind(id)
                .fetch_all(&self.read)
                .await?;
        let mut brought = checks.to_vec();
        brought.sort();
        Ok(kept_checks == brought)
    }

    pub async fn known_plugins(&self) -> Result<Vec<KnownPlugin>> {
        Ok(sqlx::query_as(
            "SELECT id, name, url, manifest, first_seen, last_seen, installed FROM known_plugins ORDER BY id",
        )
        .fetch_all(&self.read)
        .await?)
    }

    /// Keeps `id` for `url` before it first registers, as installed by
    /// palantarr (a pod just made for it): known by its id until it says its
    /// name.
    pub async fn bind_plugin(&self, id: &str, url: &str) -> Result<()> {
        sqlx::query(
            "INSERT INTO known_plugins (id, name, url, first_seen, last_seen, installed) VALUES (?1, ?1, ?2, ?3, ?3, 1)
             ON CONFLICT (id) DO UPDATE SET url = excluded.url, installed = 1",
        )
        .bind(id)
        .bind(url)
        .bind(Utc::now())
        .execute(&self.write)
        .await?;
        Ok(())
    }

    /// Every registered check, by key.
    pub async fn check_keys(&self) -> Result<Vec<CheckKey>> {
        Ok(sqlx::query_as("SELECT key, plugin, label FROM doctor_checks ORDER BY key").fetch_all(&self.read).await?)
    }

    /// Forgets a plugin and everything kept for it, at once: its checks,
    /// approvals, settings (secrets too), data, trust, install record and
    /// job history, so the next to register its id starts with none of them.
    /// False if it wasn't known.
    pub async fn forget_plugin(&self, id: &str) -> Result<bool> {
        self.forget(id, INSTALLED.iter().chain(DOCUMENTS)).await
    }

    /// Forgets `id`'s install, and what was approved, set and trusted for
    /// it: the documents it kept, and what of them waits to be sent to a
    /// server followed, stay.
    pub async fn forget_install(&self, id: &str) -> Result<()> {
        self.forget(id, INSTALLED.iter()).await.map(|_| ())
    }

    async fn forget(&self, id: &str, kept: impl Iterator<Item = &&'static str>) -> Result<bool> {
        let mut tx = self.write.begin().await?;
        for sql in kept {
            sqlx::query(*sql).bind(id).execute(&mut *tx).await?;
        }
        let done = sqlx::query("DELETE FROM known_plugins WHERE id = ?").bind(id).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(done.rows_affected() > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{file_store, hold_the_write_lock, within_a_second};

    fn checks(keys: &[&str]) -> Vec<(String, String)> {
        keys.iter().map(|k| ((*k).to_owned(), format!("label of {k}"))).collect()
    }

    #[tokio::test]
    async fn a_plugins_checks_follow_what_it_brings_until_it_is_forgotten() {
        let s = Store::in_memory().await.unwrap();
        s.remember_plugin("acme", "Acme", "http://r", "{}", &checks(&["plugin:acme", "plugin-check:acme:reach"]))
            .await
            .unwrap();
        s.remember_plugin("demo", "Demo", "http://d", "{}", &checks(&["plugin:demo"])).await.unwrap();
        // Acme drops a check it declared.
        s.remember_plugin("acme", "Acme", "http://r2", "{}", &checks(&["plugin:acme"])).await.unwrap();
        let keys: Vec<String> = s.check_keys().await.unwrap().into_iter().map(|c| c.key).collect();
        assert_eq!(keys, ["plugin:acme", "plugin:demo"]);
        let acme = s.known_plugins().await.unwrap().into_iter().find(|p| p.id == "acme").unwrap();
        assert_eq!(acme.url, "http://r2");
        assert!(acme.last_seen >= acme.first_seen);
        assert!(!acme.installed, "registered, not installed");

        assert!(s.forget_plugin("acme").await.unwrap());
        assert!(!s.forget_plugin("acme").await.unwrap());
        let keys: Vec<String> = s.check_keys().await.unwrap().into_iter().map(|c| c.key).collect();
        assert_eq!(keys, ["plugin:demo"]);
    }

    #[tokio::test]
    async fn a_heartbeat_that_changes_nothing_writes_nothing() {
        let (_tmp, s) = file_store().await;
        s.remember_plugin("acme", "Acme", "http://a", "{}", &checks(&["plugin:acme"])).await.unwrap();
        let held = hold_the_write_lock(&s).await;
        let acme = checks(&["plugin:acme"]);
        let again = s.remember_plugin("acme", "Acme", "http://a", "{}", &acme);
        palantarr_sdk::testing::comes("nothing to write: no wait on the writer", again).await.unwrap();
        let moved = s.remember_plugin("acme", "Acme", "http://a", r#"{"v":2}"#, &acme);
        assert!(within_a_second(moved).await.is_none(), "a change waits its turn to write");
        held.close().await.unwrap();
    }

    #[tokio::test]
    async fn a_heartbeat_past_the_resolution_notes_when() {
        let s = Store::in_memory().await.unwrap();
        s.remember_plugin("acme", "Acme", "http://a", "{}", &[]).await.unwrap();
        let long_ago = Utc::now() - LAST_SEEN_RESOLUTION * 2;
        sqlx::query("UPDATE known_plugins SET last_seen = ?").bind(long_ago).execute(&s.write).await.unwrap();
        s.remember_plugin("acme", "Acme", "http://a", "{}", &[]).await.unwrap();
        assert!(s.known_plugins().await.unwrap()[0].last_seen > long_ago + LAST_SEEN_RESOLUTION);
    }

    #[tokio::test]
    async fn a_plugin_palantarr_installed_stays_installed_until_forgotten() {
        let s = Store::in_memory().await.unwrap();
        s.remember_plugin("acme", "Acme", "http://a", "{}", &[]).await.unwrap();
        s.bind_plugin("acme", "http://pod").await.unwrap();
        s.bind_plugin("pod", "http://pod2").await.unwrap();
        s.remember_plugin("pod", "Pod", "http://pod2", "{}", &[]).await.unwrap();
        let installed = |s: Vec<KnownPlugin>| s.into_iter().filter(|p| p.installed).map(|p| p.id).collect::<Vec<_>>();
        assert_eq!(installed(s.known_plugins().await.unwrap()), ["acme", "pod"], "registering keeps it");
        s.forget_plugin("pod").await.unwrap();
        s.remember_plugin("pod", "Pod", "http://pod2", "{}", &[]).await.unwrap();
        assert_eq!(installed(s.known_plugins().await.unwrap()), ["acme"], "forgotten, it's only registered");
    }

    #[tokio::test]
    async fn an_install_forgotten_leaves_its_users_documents() {
        let s = Store::in_memory().await.unwrap();
        s.remember_plugin("acme", "Acme", "http://a", "{}", &[]).await.unwrap();
        s.set_capability_grant("acme", "films.open", Some(true)).await.unwrap();
        sqlx::query("INSERT INTO plugin_data VALUES ('acme', 'ada', 'places', 'k', '1', 1, ?, NULL)")
            .bind(Utc::now())
            .execute(&s.write)
            .await
            .unwrap();
        s.forget_install("acme").await.unwrap();
        assert!(s.known_plugins().await.unwrap().is_empty());
        assert_eq!(s.capability_grant("acme", "films.open").await.unwrap(), None);
        let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM plugin_data").fetch_one(&s.read).await.unwrap();
        assert_eq!(left, 1);
    }

    #[tokio::test]
    async fn an_installed_plugins_url_is_its_binding() {
        // A registration from elsewhere, recorded just after the installer
        // bound the id, would move the binding there on the next start.
        let s = Store::in_memory().await.unwrap();
        s.bind_plugin("acme", "http://pod").await.unwrap();
        s.remember_plugin("acme", "Acme", "http://elsewhere", "{}", &[]).await.unwrap();
        assert_eq!(s.known_plugins().await.unwrap()[0].url, "http://pod");
    }

    #[tokio::test]
    async fn a_forgotten_plugin_leaves_nothing_for_the_next_to_take_that_id() {
        use crate::{plugin_data::Scope, plugin_settings::SettingChange, plugin_trust::SignedBy};
        let s = Store::in_memory().await.unwrap();
        let now = chrono::Utc::now();
        for id in ["acme", "demo"] {
            s.remember_plugin(id, id, "http://p", "{}", &[]).await.unwrap();
            s.set_capability_grant(id, "acts-with.manage_plugins", Some(true)).await.unwrap();
            s.change_plugin_settings(id, &[SettingChange::Set { id: "key", value: "v".into(), secret: true }])
                .await
                .unwrap();
            s.put_doc(Scope { plugin: id, owner: "" }, "c", "k", &serde_json::json!(1), None).await.unwrap().unwrap();
            s.record_plugin_signature(
                id,
                Some(&SignedBy { issuer: "i", identity: "who", ..SignedBy::default() }),
                Some("sha256:ab"),
            )
            .await
            .unwrap();
            s.record_job_run(id, "job", now, now, &palantarr_sdk::JobOutcome::ok("ok")).await.unwrap();
        }

        assert!(s.forget_plugin("acme").await.unwrap());

        assert_eq!(s.capability_grant("acme", "acts-with.manage_plugins").await.unwrap(), None);
        assert!(s.plugin_settings("acme").await.unwrap().is_empty());
        assert_eq!(s.plugin_settings_version("acme").await.unwrap(), 0);
        assert!(s.doc(Scope { plugin: "acme", owner: "" }, "c", "k").await.unwrap().is_none());
        assert!(s.plugin_trust("acme").await.unwrap().is_none());
        assert!(s.recent_job_runs(10).await.unwrap().iter().all(|r| r.plugin != "acme"));
        // Another plugin's are its own.
        assert_eq!(s.capability_grant("demo", "acts-with.manage_plugins").await.unwrap(), Some(true));
        assert_eq!(s.plugin_settings("demo").await.unwrap().len(), 1);
        assert!(s.doc(Scope { plugin: "demo", owner: "" }, "c", "k").await.unwrap().is_some());
        assert!(s.plugin_trust("demo").await.unwrap().is_some());
        assert!(s.recent_job_runs(10).await.unwrap().iter().any(|r| r.plugin == "demo"));
    }
}
