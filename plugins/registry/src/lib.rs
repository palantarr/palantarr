//! The registry plugin: the app's Plugins page. It reads plugin registries
//! (YAML indexes, palantarr's own by default) and shows what they list
//! beside what's installed here: each installed plugin's state and what it
//! provides. Without it, the app shows its own plugin table instead.
//!
//! Installing is one click through the server's installer (in-process or
//! Kubernetes), or by instructions (the chart, or compose) without one.

mod installs;
mod listings;
mod sources;

use std::sync::Arc;

use async_trait::async_trait;
use futures::lock::Mutex;
use palantarr_sdk::{
    AppRequest, Dataset, DatasetRows, Doc, Field, FieldKind, Fill, FillContent, FillContext, FillData, ImageSize,
    Manifest, PluginReport, Section, Setting, SettingKind, Ui, View,
    plugin::ImageResponse,
    runtime::{self, Plugin, PluginError, UiFile, host},
};
use serde_json::{Value, json};

use crate::{
    installs::{forget_recorded, refused_or_bad},
    listings::{installed_rows, updates_stat},
    sources::Cache,
};

pub use palantarr_sdk::index;
pub use palantarr_sdk::index::{BUNDLED_INDEX, DEFAULT_INDEX};

pub use crate::{
    installs::Recorded,
    listings::{Installed, Provided, Shown, State, capability_words, is_newer, shown, use_choices},
    sources::{Loaded, Source, fallback, load, screenshot_bytes, source_rows, sources},
};

pub const ID: &str = "registry";
const ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='M3 9 5 4h14l2 5'/%3E%3Cpath d='M3 9h18v11H3z'/%3E%3Cpath d='M9 13h6'/%3E%3C/svg%3E";

/// The registry plugin.
#[derive(Clone, Default)]
pub struct Registry {
    cache: Arc<Mutex<Cache>>,
}

#[async_trait]
impl Plugin for Registry {
    fn manifest(&self) -> Manifest {
        Manifest {
            uses: vec![palantarr_sdk::uses::Use::Tools],
            id: ID.into(),
            name: "Plugin store".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            settings: settings(),
            // Its default source, for a store hosted as a component.
            allowed_hosts: vec![palantarr_sdk::index::DEFAULT_HOST.into()],
            views: vec![View {
                id: "store".into(),
                label: "Plugins".into(),
                icon: Some(ICON.into()),
                section: Section::Admin,
                order: 10,
                ui: Ui { module: "store.js".into(), element: "palantarr-store".into() },
                needs: Some("manage_plugins".into()),
                by_media_type: false,
                // The sidebar's Plugins entry opens it.
                unlisted: true,
                search_results: false,
                plugins_page: true,
                reads: vec![],
            }],
            fills: vec![Fill {
                id: "updates".into(),
                slot: "plugins.badge".into(),
                label: "Plugin updates".into(),
                order: 0,
                content: FillContent::Stat,
                needs: Some("manage_plugins".into()),
                ..Default::default()
            }],
            datasets: vec![Dataset {
                id: "plugins".into(),
                label: "Installed plugins".into(),
                description: Some("Installed plugins with kind, state and version.".into()),
                fields: vec![
                    Field::new("id", "ID", FieldKind::Text),
                    Field::new("name", "Name", FieldKind::Text),
                    Field::new("kind", "Kind", FieldKind::Enum),
                    Field::new("state", "State", FieldKind::Enum),
                    Field::new("version", "Version", FieldKind::Text),
                ],
                needs: Some("manage_plugins".into()),
            }],
            reports: vec![
                PluginReport {
                    id: "registry-installed".into(),
                    name: "Installed plugins".into(),
                    description: Some("Overview of installed plugins with live status.".into()),
                    spec: json!({
                        "render": "table",
                        "series": [{
                            "label": "Installed plugins",
                            "source": "dataset:registry:plugins",
                            "metric": { "kind": "rows" },
                            "filters": [],
                            "sort_by": "name",
                            "sort": "asc",
                            "columns": ["name", "kind", "state", "version"]
                        }]
                    }),
                    needs: Some("manage_plugins".into()),
                    ..Default::default()
                },
                PluginReport {
                    id: "registry-by-kind".into(),
                    name: "Plugins by kind".into(),
                    description: Some("Installed plugins grouped by kind (integration, native, demo).".into()),
                    spec: json!({
                        "render": "pie",
                        "series": [{
                            "label": "Plugins",
                            "source": "dataset:registry:plugins",
                            "metric": { "kind": "count" },
                            "group_by": "kind",
                            "filters": []
                        }]
                    }),
                    needs: Some("manage_plugins".into()),
                    ..Default::default()
                },
            ],
            docs: vec![
                Doc::operating("Plugin store", "Plugin store is the Plugins page in the sidebar's admin section."),
                Doc::administering("Plugin store", "Browse, configure and manage installed and available plugins."),
            ],
            acts_with: vec!["manage_plugins".into()],
            ..Default::default()
        }
    }

    async fn dataset(&self, id: &str) -> Result<DatasetRows, PluginError> {
        if id != "plugins" {
            return Err(PluginError::Unsupported);
        }
        runtime::require("manage_plugins")?;
        let (_, listings) = self.load_shown(false).await?;
        Ok(DatasetRows { rows: installed_rows(listings) })
    }

    async fn fill(&self, id: &str, _context: FillContext) -> Result<FillData, PluginError> {
        if id != "updates" {
            return Err(PluginError::BadRequest(format!("no fill {id}")));
        }
        runtime::require("manage_plugins")?;
        let (_, listings) = self.load_shown(false).await?;
        Ok(updates_stat(&listings))
    }

    async fn app(&self, r: AppRequest) -> Result<Value, PluginError> {
        match (r.method.as_str(), r.path.as_str()) {
            ("GET", "listings") => {
                runtime::require("manage_plugins")?;
                self.listings_page(r.query.get("refresh").is_some_and(|v| v == "1")).await
            }
            ("POST", "install") => {
                let h = managing_host()?;
                self.install(&h, &r.body.unwrap_or_default()).await
            }
            ("POST", "uninstall") => {
                let h = managing_host()?;
                let id = named_id(r.body.as_ref())?;
                h.host_uninstall(&id).await.map_err(refused_or_bad)?;
                forget_recorded(&h, &id).await?;
                Ok(json!({ "uninstalled": id }))
            }
            ("POST", "forget") => {
                let h = managing_host()?;
                let id = named_id(r.body.as_ref())?;
                h.forget_plugin(&id).await.map_err(refused_or_bad)?;
                forget_recorded(&h, &id).await?;
                Ok(json!({ "forgotten": id }))
            }
            _ => Err(PluginError::BadRequest(format!("no {} {}", r.method, r.path))),
        }
    }

    async fn image(&self, reference: &str, _size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        let parts: Vec<_> = reference.split('/').collect();
        let [prefix, id, idx_str] = parts.as_slice() else { return Ok(None) };
        if *prefix != "s" {
            return Ok(None);
        }
        let Ok(idx) = idx_str.parse::<usize>() else { return Ok(None) };
        let registries = self.registries(false).await;
        let found = registries.iter().find_map(|r| {
            let l = r.listings.iter().find(|l| l.id == *id)?;
            let shot = l.screenshots.get(idx)?;
            Some((r.url.as_str(), shot.src.as_str()))
        });
        let Some((base, src)) = found else { return Ok(None) };
        let (body, content_type) = screenshot_bytes(base, src).await.map_err(PluginError::Upstream)?;
        Ok(Some(ImageResponse {
            content_type: content_type.into(),
            body,
            cache_control: Some("public, max-age=3600".into()),
            etag: None,
        }))
    }

    fn ui_file(&self, path: &str) -> Option<UiFile> {
        match path {
            "store.js" => Some(UiFile::module(include_str!("../ui/store.js"))),
            "install.js" => Some(UiFile::module(include_str!("../ui/install.js"))),
            _ => None,
        }
    }

    palantarr_sdk::guides!();
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }
}

fn settings() -> Vec<Setting> {
    settings_for(&std::env::var("PALANTARR_VERSION").unwrap_or_default())
}

/// The settings of a build of `version`: a release's store lists the
/// release's own plugins by default (the index its image carries).
fn settings_for(version: &str) -> Vec<Setting> {
    vec![
        Setting::new("indexes", "Sources", SettingKind::List)
            .fields(vec![
                Setting::new("url", "Index", SettingKind::Text)
                    .required()
                    .describe("A registry's index.yaml: a URL or a file:// path"),
                Setting::new("allowUnsigned", "Allow unsigned installs", SettingKind::Bool)
                    .default_value(false)
                    .describe("Install its plugins without a verified signature (their screens run framed)"),
            ])
            .default_value(json!([{ "url": palantarr_sdk::index::default_indexes(version)[0] }]))
            .describe(
                "Where the store's plugins come from; the first to list a plugin wins. Each is someone's code you \
                 may run: add only those you trust. From the environment, comma-separated index URLs.",
            ),
    ]
}

/// The server, for a caller who may manage plugins.
fn managing_host() -> Result<runtime::Host, PluginError> {
    runtime::require("manage_plugins")?;
    host().ok_or_else(|| PluginError::Upstream("not registered with a server".into()))
}

/// The plugin a request's `body` names.
fn named_id(body: Option<&Value>) -> Result<String, PluginError> {
    let id = body.and_then(|b| b.get("id")).and_then(Value::as_str).unwrap_or_default().to_owned();
    if id.is_empty() {
        return Err(PluginError::BadRequest("which plugin?".into()));
    }
    Ok(id)
}

/// Verifies load status, icons, and screenshots for every listing in `loaded`.
pub async fn verify_loaded(file: &str, loaded: &Loaded) -> Result<(), String> {
    if let Some(e) = &loaded.error {
        return Err(format!("{file}: {e}"));
    }
    let no_icon: Vec<_> = loaded.listings.iter().filter(|l| l.icon.is_empty()).map(|l| l.id.as_str()).collect();
    if !no_icon.is_empty() {
        return Err(format!("{file}: no icon file for {}", no_icon.join(", ")));
    }
    for l in &loaded.listings {
        for s in &l.screenshots {
            if let Err(e) = screenshot_bytes(file, &s.src).await {
                return Err(format!("{file}: screenshot '{}' for {}: {e}", s.src, l.id));
            }
        }
    }
    Ok(())
}

/// Rewrites screenshot paths to static demo asset URLs when `demo` is true.
pub fn apply_demo_screenshots(listings: &mut [Shown], raw_listings: &[index::Listing], demo: bool) {
    if !demo {
        return;
    }
    for s in listings {
        if let Some(raw) = raw_listings.iter().find(|l| l.id == s.listing.id) {
            for (shown_shot, raw_shot) in s.listing.screenshots.iter_mut().zip(&raw.screenshots) {
                shown_shot.src = format!("assets/registry/{}", raw_shot.src);
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(Registry, Registry::new());

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use palantarr_sdk::index::Listing;

    use super::*;

    pub(crate) fn listing(id: &str) -> Listing {
        Listing {
            id: id.into(),
            name: id.into(),
            description: "d".into(),
            kind: index::Kind::Native,
            status: index::Status::Prototype,
            icon: String::new(),
            screenshots: vec![],
            media_types: vec![],
            uses: vec![],
            offers: vec![],
            upstream: None,
            requires: vec![],
            contract: None,
            license: None,
            source: None,
            docs: None,
            signer: None,
            versions: vec![],
        }
    }

    #[test]
    fn its_manifest_is_valid() {
        assert_eq!(Registry::new().manifest().problems(), Vec::<String>::new());
    }

    #[tokio::test]
    async fn the_plugins_dataset_is_only_for_someone_who_manages_plugins() {
        let r = Registry::new().dataset("plugins").await;
        assert!(matches!(r, Err(PluginError::Forbidden(_))), "{r:?}");
        let r = Registry::new().dataset("updates").await;
        assert!(matches!(r, Err(PluginError::Unsupported)), "{r:?}");
    }

    #[tokio::test]
    async fn the_store_is_read_and_changed_only_by_someone_who_manages_plugins() {
        for (method, path) in [("GET", "listings"), ("POST", "install"), ("POST", "uninstall"), ("POST", "forget")] {
            let asked = AppRequest { method: method.into(), path: path.into(), query: BTreeMap::new(), body: None };
            let r = Registry::new().app(asked).await;
            assert!(matches!(r, Err(PluginError::Forbidden(_))), "{method} {path}: {r:?}");
        }
    }

    #[tokio::test]
    async fn image_rejects_invalid_and_unknown_screenshot_references() {
        let reg = Registry::new();
        assert!(reg.image("invalid", ImageSize::Thumb).await.unwrap().is_none());
        assert!(reg.image("x/id/0", ImageSize::Thumb).await.unwrap().is_none());
        assert!(reg.image("s/id/notanumber", ImageSize::Thumb).await.unwrap().is_none());
        assert!(reg.image("s/no-such-plugin/0", ImageSize::Thumb).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn verify_loaded_and_demo_rewrite_handle_listings() {
        let empty =
            Loaded { named: vec![], url: String::new(), listings: vec![], error: None, note: None, signer: None };
        assert!(verify_loaded("/nonexistent/index.yaml", &empty).await.is_ok());
        let bad = Loaded {
            named: vec![],
            url: String::new(),
            listings: vec![],
            error: Some("boom".into()),
            note: None,
            signer: None,
        };
        assert!(verify_loaded("/nonexistent/index.yaml", &bad).await.is_err());
        let missing = Loaded {
            named: vec![],
            url: String::new(),
            listings: vec![listing("x")],
            error: None,
            note: None,
            signer: None,
        };
        assert!(verify_loaded("/nonexistent/index.yaml", &missing).await.is_err());
        let mut s = shown(&[], &[], &[]);
        apply_demo_screenshots(&mut s, &[], false);
        apply_demo_screenshots(&mut s, &[], true);
        assert!(s.is_empty());
    }
}
