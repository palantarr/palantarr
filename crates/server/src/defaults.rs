//! The plugins a deployment installs by default (`PALANTARR_DEFAULT_PLUGINS`):
//! each resolved from the registries' index and installed through the active
//! installer, like an install from the plugin store: signed, versioned,
//! updatable. Each is installed once: one an admin removes stays removed.
//! One already running is left as it is. One that can't be installed yet
//! (offline, no installer) is tried again until it is, and the Doctor says
//! why it isn't.

use std::{collections::BTreeMap, time::Duration};

use palantarr_sdk::{index::Artifact, under_way::to_its_end};
use serde::{Deserialize, Serialize};

use crate::api::AppState;

/// Where what's been done is kept (instance settings).
pub const KEY: &str = "default_plugins";

/// How often pending defaults are tried again.
const RETRY: Duration = Duration::from_secs(60);

/// What's been done with the deployment's defaults.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Record {
    /// Installed (or found running) once: never again.
    #[serde(default)]
    pub installed: Vec<String>,
    /// Not installed yet, and why.
    #[serde(default)]
    pub pending: BTreeMap<String, String>,
}

impl Record {
    /// What's been done; nothing yet if there's no record. One that can't
    /// be read is an error: taken as empty, every default an admin removed
    /// would be installed again.
    pub async fn load(store: &palantarr_store::Store) -> palantarr_store::Result<Record> {
        Ok(store.instance_setting_as(KEY).await?.unwrap_or_default())
    }
}

/// A deployment's default plugins, and the indexes they're found in.
#[derive(Debug, Clone, Default)]
pub struct DefaultPlugins {
    specs: Vec<String>,
    index_urls: Vec<String>,
}

impl DefaultPlugins {
    /// `specs` are `id` or `id@version`.
    pub fn new(specs: Vec<String>, index_urls: Vec<String>) -> Self {
        DefaultPlugins { specs, index_urls }
    }

    /// `PALANTARR_DEFAULT_PLUGINS` (comma-separated), read through `var`,
    /// from the indexes in `PALANTARR_PLUGIN_INDEXES`.
    pub fn from_env(var: impl Fn(&str) -> Option<String>) -> Self {
        let specs = var("PALANTARR_DEFAULT_PLUGINS")
            .map(|v| v.split([',', '\n']).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect())
            .unwrap_or_default();
        DefaultPlugins::new(specs, crate::plugin_index::urls_from_env())
    }

    /// The same, for a build that carries its registry index at `file`
    /// rather than where an image has it (`index::BUNDLED_INDEX`).
    pub fn carrying(mut self, file: &std::path::Path) -> Self {
        for url in self.index_urls.iter_mut().filter(|url| *url == palantarr_sdk::index::BUNDLED_INDEX) {
            *url = file.display().to_string();
        }
        self
    }

    /// Installs each default not installed before; what's still pending, and
    /// why. Kept in the store, for the next start and the Doctor. Without a
    /// readable record, nothing is installed or kept: every default pending.
    pub async fn install_pending(&self, s: &AppState) -> Vec<(String, String)> {
        let mut record = match Record::load(&s.store).await {
            Ok(record) => record,
            Err(e) => {
                tracing::error!(error = %e, "the default plugins' record can't be read: none installed");
                let why = format!("the record of what's been installed can't be read: {e}");
                return self.specs.iter().map(|spec| (spec.clone(), why.clone())).collect();
            }
        };
        let live: Vec<String> = s.registry.live().into_iter().map(|p| p.manifest.id.clone()).collect();
        let todo: Vec<&String> = self
            .specs
            .iter()
            .filter(|spec| !record.installed.iter().any(|i| i == palantarr_sdk::index::parse_spec(spec).0))
            .collect();
        record.pending.clear();
        let artifact = s.installer.artifact();
        let indexes = if todo.is_empty() || artifact.is_none() {
            vec![]
        } else {
            let (loaded, errors) = crate::plugin_index::load_all(s.registry.http(), &self.index_urls).await;
            for e in errors {
                tracing::warn!(error = %e, "plugin index unreadable");
            }
            loaded
        };
        for spec in todo {
            let id = palantarr_sdk::index::parse_spec(spec).0.to_owned();
            if live.contains(&id) {
                tracing::info!(plugin = %id, "default plugin already running");
                record.installed.push(id);
                continue;
            }
            let Some(artifact) = artifact else {
                record.pending.insert(
                    id,
                    "there's no plugin installer: run it yourself, or turn on the in-process plugin host or the \
                     Kubernetes installer"
                        .into(),
                );
                continue;
            };
            let installed = to_its_end(self.install(s, &indexes, spec, artifact)).await;
            match installed.unwrap_or_else(Err) {
                Ok(version) => {
                    tracing::info!(plugin = %id, %version, "default plugin installed");
                    crate::telemetry::audit(
                        "deployment",
                        "plugin.install",
                        "plugin",
                        &id,
                        &format!("version={version}"),
                    );
                    record.installed.push(id);
                }
                Err(why) => {
                    tracing::warn!(plugin = %id, error = %why, "default plugin not installed yet");
                    record.pending.insert(id, why);
                }
            }
        }
        let kept =
            async { Ok::<_, anyhow::Error>(s.store.put_instance_setting(KEY, &serde_json::to_value(&record)?).await?) };
        if let Err(e) = kept.await {
            tracing::error!(error = %e, "couldn't keep the default plugins' record");
        }
        record.pending.into_iter().collect()
    }

    async fn install(
        &self,
        s: &AppState,
        indexes: &[crate::plugin_index::Loaded],
        spec: &str,
        artifact: Artifact,
    ) -> Result<String, String> {
        let req = crate::plugin_index::resolve(indexes, spec, artifact)?;
        let id = req.id.clone();
        let installed = s.installer.install(req).await.map_err(|e| e.to_string())?;
        s.changed(&id);
        Ok(installed.version)
    }

    /// Installs the pending defaults now, then again every minute until
    /// none is left (or none can be, without an installer). With none, what
    /// was pending before no longer is.
    pub fn spawn(self, s: AppState) {
        tokio::spawn(async move {
            loop {
                let pending = self.install_pending(&s).await;
                let no_installer = s.installer.artifact().is_none();
                if pending.is_empty() || no_installer {
                    break;
                }
                tokio::time::sleep(RETRY).await;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::index::{BUNDLED_INDEX, DEFAULT_INDEX};

    use super::*;

    #[test]
    fn an_app_reads_the_index_it_carries_where_an_image_reads_its_own() {
        let urls = |of: [&str; 2]| of.map(str::to_owned).to_vec();
        let at = std::path::Path::new("data/registry-index.yaml");
        let release = DefaultPlugins::new(vec![], urls([BUNDLED_INDEX, DEFAULT_INDEX])).carrying(at);
        assert_eq!(
            release.index_urls,
            urls(["data/registry-index.yaml", DEFAULT_INDEX]),
            "its own first, as a release's"
        );
        let main = DefaultPlugins::new(vec![], urls([DEFAULT_INDEX, BUNDLED_INDEX])).carrying(at);
        assert_eq!(main.index_urls, urls([DEFAULT_INDEX, "data/registry-index.yaml"]));
        let given = DefaultPlugins::new(vec![], vec!["https://r.example/index.yaml".into()]).carrying(at);
        assert_eq!(given.index_urls, ["https://r.example/index.yaml"], "a deployment's own stand");
    }
}
