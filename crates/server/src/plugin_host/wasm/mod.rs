//! The plugin host itself (the `plugin-host` feature): hosted plugins
//! installed, started and kept registered.

mod bridge;
mod compiled;
mod context;
mod deadline;
mod followed;
mod install;
mod limits;
mod outbound;
mod output;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
    time::Duration,
};

use futures::{StreamExt as _, stream};
use palantarr_sdk::{HostInstallRequest, HostMode, HostStatus, HostedPlugin, InstallSource, ManagedBy, Manifest};
use palantarr_store::{Store, hosted_plugins::HostedPlugin as InstallRecord};
use tokio::sync::{Mutex, oneshot};
use wasmtime::Engine;

use self::{
    bridge::{BridgeContext, start_bridge},
    context::sync_plugin_context,
    install::{
        Fetched, InstallDeps, Signature, fetch_checked, holds_module, keep_registered, managed_by_str,
        path_to_file_url, probe_manifest, restore_module,
    },
};
use super::{CALL_TIMEOUT, HostConfig, HostError};
use crate::registry::Registry;

/// How many plugins a start loads at once: compiling one keeps a thread
/// busy, starting one waits on its answers.
const LOADS_AT_ONCE: usize = 4;

#[derive(Clone, Default)]
pub struct PluginHost {
    inner: Arc<Mutex<Inner>>,
    enabled_flag: Arc<std::sync::atomic::AtomicBool>,
    /// Held while whose an id is is settled and its plugin put in place.
    settling: Arc<Mutex<()>>,
}

impl PluginHost {
    pub fn disabled() -> Self {
        PluginHost::default()
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled_flag.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub async fn start(cfg: HostConfig, registry: Registry, store: Store) -> Result<Self, String> {
        if !cfg.enabled {
            return Ok(PluginHost::disabled());
        }

        let (engine, ticker) = deadline::engine()?;

        let plugins_storage = cfg.data_dir.map(|d| d.join("plugins"));
        if let Some(dir) = &plugins_storage {
            tokio::fs::create_dir_all(dir).await.map_err(|e| format!("create plugin dir {}: {e}", dir.display()))?;
        }

        let compiled = plugins_storage
            .as_ref()
            .zip(cfg.sealer.clone())
            .map(|(dir, sealer)| compiled::Kept::new(dir.join("compiled"), sealer));

        let host = PluginHost {
            inner: Arc::new(Mutex::new(Inner {
                enabled: true,
                engine: Some(engine),
                registry: Some(registry),
                store: Some(store),
                sealer: cfg.sealer,
                sig_policy: cfg.sig_policy,
                server_plugin_url: cfg.server_plugin_url,
                call_timeout: cfg.call_timeout.unwrap_or(CALL_TIMEOUT),
                plugins_storage: plugins_storage.clone(),
                compiled: compiled.clone(),
                plugins: HashMap::new(),
                errors: vec![],
                follows: cfg.follows,
                _ticker: Some(ticker),
            })),
            enabled_flag: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            settling: Arc::default(),
        };

        // 1. Pre-mounted read-only .wasm files from PALANTARR_PLUGINS_DIR.
        if let Some(dir) = &cfg.plugins_dir {
            host.load_from_dir(dir).await;
        }

        // 2. Plugins installed from the app, by their records in the store:
        //    modules from <data_dir>/plugins, or fetched again.
        if let Some(dir) = &plugins_storage {
            host.load_persisted(dir).await;
        }

        // 3. Declarative plugins from PALANTARR_PLUGINS.
        if !cfg.declarative.is_empty() {
            host.reconcile_declarative(&cfg.declarative, &cfg.index_urls).await;
        }

        // What no plugin started with is of plugins gone, or older engines.
        if let Some(kept) = compiled {
            let _ = tokio::task::spawn_blocking(move || kept.prune()).await;
        }

        tracing::info!("in-process WebAssembly plugin host enabled");
        Ok(host)
    }

    pub async fn status(&self) -> HostStatus {
        let inner = self.inner.lock().await;
        let mut plugins: Vec<HostedPlugin> = inner.plugins.values().map(|r| r.info.clone()).collect();
        plugins.sort_by(|a, b| a.id.cmp(&b.id));
        HostStatus {
            enabled: inner.enabled,
            mode: if inner.enabled { HostMode::Wasm } else { HostMode::Disabled },
            plugins_dir: inner.plugins_storage.as_ref().map(|p| p.display().to_string()),
            plugins,
            provided_pods: vec![],
        }
    }

    pub async fn errors(&self) -> Vec<(String, String)> {
        self.inner.lock().await.errors.clone()
    }

    pub async fn install(&self, req: HostInstallRequest) -> Result<HostedPlugin, HostError> {
        self.install_managed(req, ManagedBy::Ui, true, Signature::Checked).await
    }

    /// Re-resolves stored settings and the outbound hosts its URLs name for
    /// a hosted `.wasm` plugin (called when an admin updates plugin settings).
    pub async fn refresh_plugin(&self, id: &str) {
        let snapshot = {
            let inner = self.inner.lock().await;
            let Some(running) = inner.plugins.get(id) else { return };
            let (Some(registry), Some(store)) = (inner.registry.clone(), inner.store.clone()) else { return };
            (
                (running.manifest.clone(), running.info.managed_by),
                running.ctx.clone(),
                registry,
                store,
                inner.sealer.clone(),
                inner.server_plugin_url.clone(),
            )
        };
        let ((manifest, managed_by), ctx, registry, store, sealer, server) = snapshot;
        sync_plugin_context(&manifest, managed_by, &store, sealer.as_ref(), &registry, server.as_deref(), &ctx).await;
    }

    /// What an install needs, while the host is on.
    async fn deps(&self) -> Result<InstallDeps, HostError> {
        let inner = self.inner.lock().await;
        if !inner.enabled {
            return Err(HostError::Disabled("plugin host is disabled: set PALANTARR_PLUGIN_HOST=true".into()));
        }
        InstallDeps::of(&inner)
    }

    async fn install_managed(
        &self,
        req: HostInstallRequest,
        managed_by: ManagedBy,
        persist: bool,
        signature: Signature,
    ) -> Result<HostedPlugin, HostError> {
        let deps = self.deps().await?;
        let fetched = fetch_checked(&req, &deps, signature).await?;
        self.run(deps, fetched, req.id.trim(), managed_by, persist).await
    }

    /// Runs the module `fetched`, the plugin `id` (any, when empty): asked
    /// what it is with nothing open to it, then put in place.
    async fn run(
        &self,
        deps: InstallDeps,
        fetched: Fetched,
        id: &str,
        managed_by: ManagedBy,
        persist: bool,
    ) -> Result<HostedPlugin, HostError> {
        let started = self.begin(&deps, &fetched, id, managed_by).await?;
        self.settle(deps, fetched, started, managed_by, persist).await
    }

    /// The module `fetched`, the plugin `id` (any, when empty), running and
    /// asked what it is, with nothing open to it and not yet in place.
    async fn begin(
        &self,
        deps: &InstallDeps,
        fetched: &Fetched,
        id: &str,
        managed_by: ManagedBy,
    ) -> Result<Started, HostError> {
        // Compiled, or its kept compilation loaded, on a blocking thread.
        let (engine, bytes, sha, kept) =
            (deps.engine.clone(), fetched.bytes.clone(), fetched.sha.clone(), deps.compiled.clone());
        let pre = tokio::task::spawn_blocking(move || compiled::ready(&engine, &bytes, &sha, kept.as_ref()))
            .await
            .map_err(|e| HostError::Failed(format!("compile task failed: {e}")))?
            .map_err(|e| HostError::BadRequest(format!("invalid wasm component: {e}")))?;

        let bridge_ctx = Arc::new(RwLock::new(BridgeContext { plugin: fetched.source.clone(), ..Default::default() }));
        let (url, stop_tx) = start_bridge(pre, bridge_ctx.clone(), deps.call_timeout)
            .await
            .map_err(|e| HostError::Failed(format!("bridge bind failed: {e}")))?;

        let manifest = match probe_manifest(&deps.registry, &url, id, managed_by).await {
            Ok(m) => m,
            Err(e) => {
                let _ = stop_tx.send(());
                return Err(e);
            }
        };
        Ok(Started { manifest, url, ctx: bridge_ctx, stop: stop_tx })
    }

    /// Why a plugin managed by `managed_by` can't take the place of what
    /// has `manifest`'s id here, if it can't: the app's own installs replace
    /// each other, and one taken from the server followed; that one, only
    /// itself.
    async fn taken(&self, manifest: &Manifest, managed_by: ManagedBy) -> Option<HostError> {
        let id = &manifest.id;
        match managed_by {
            ManagedBy::Followed if !manifest.on_devices.takes_it() => {
                Some(HostError::BadRequest(format!("{id} isn't a plugin for devices")))
            }
            ManagedBy::Followed => self.not_followed(id).await.map(HostError::Conflict),
            ManagedBy::Ui => {
                let inner = self.inner.lock().await;
                let existing = inner.plugins.get(id)?.info.managed_by;
                let locked = !matches!(existing, ManagedBy::Ui | ManagedBy::Followed);
                locked.then(|| HostError::Conflict(elsewhere(id, existing)))
            }
            _ => None,
        }
    }

    /// Puts a plugin that `started` in place: its settings and what's open
    /// to it resolved, its install kept, and it registered.
    async fn settle(
        &self,
        deps: InstallDeps,
        fetched: Fetched,
        started: Started,
        managed_by: ManagedBy,
        persist: bool,
    ) -> Result<HostedPlugin, HostError> {
        let Started { manifest, url, ctx: bridge_ctx, stop: stop_tx } = started;
        let _settling = self.settling.lock().await;
        if let Some(refused) = self.taken(&manifest, managed_by).await {
            let _ = stop_tx.send(());
            return Err(refused);
        }
        // Resolve settings and dynamic outbound allowlist before registering.
        let initial_sources = deps.sync(&manifest, managed_by, &bridge_ctx).await;

        let file = match fetched.keep(&deps, &manifest.id, persist, managed_by).await {
            Ok(file) => file,
            Err(e) => {
                let _ = stop_tx.send(());
                return Err(HostError::Failed(format!("not installed: {e}")));
            }
        };

        let registry = &deps.registry;
        let before = registry.reserve_wasm(&manifest.id, &url, managed_by_str(managed_by));

        if let Err(e) = registry
            .register(
                &url,
                initial_sources,
                Some(InstallSource::wasm(managed_by_str(managed_by))),
                registry.key_of(&manifest.id).as_deref(),
                Some(&manifest.id),
            )
            .await
        {
            match before {
                // The one running keeps its place.
                Some((url, by)) => drop(registry.reserve_wasm(&manifest.id, &url, &by)),
                None => registry.unreserve_wasm(&manifest.id),
            }
            let _ = stop_tx.send(());
            return Err(HostError::Failed(format!("register failed: {e:?}")));
        }
        // Refresh once more now that `registry.key_of(&manifest.id)` is issued.
        deps.sync(&manifest, managed_by, &bridge_ctx).await;

        if let Err(e) = crate::data_versions::registered(&deps.store, registry, &manifest.id).await {
            tracing::error!(plugin = %manifest.id, error = %e, "which version writes a plugin's data wasn't recorded");
        }
        if let Err(e) = crate::plugin_store::remember(&deps.store, &manifest, &url).await {
            tracing::error!(plugin = %manifest.id, error = %e, "couldn't record hosted plugin checks or storage indexes");
        }
        let stop = keep_registered(deps, manifest.clone(), bridge_ctx.clone(), url, managed_by, stop_tx);

        let info = HostedPlugin {
            id: manifest.id.clone(),
            version: manifest.version.clone(),
            source: fetched.source,
            sha256: format!("sha256:{}", fetched.sha),
            managed_by,
        };

        let mut inner = self.inner.lock().await;
        inner.plugins.insert(
            manifest.id.clone(),
            RunningWasm { info: info.clone(), manifest, ctx: bridge_ctx, file, stop: Some(stop) },
        );
        tracing::info!(plugin = %info.id, version = %info.version, managed_by = managed_by_str(managed_by), "hosted wasm plugin started");
        Ok(info)
    }

    pub async fn uninstall(&self, id: &str) -> Result<bool, HostError> {
        let (registry, store, storage_dir) = {
            let mut inner = self.inner.lock().await;
            if !inner.enabled {
                return Err(HostError::Disabled("plugin host is disabled: set PALANTARR_PLUGIN_HOST=true".into()));
            }
            let Some(existing) = inner.plugins.get(id) else {
                return Err(HostError::NotFound(format!("no hosted plugin {id}")));
            };
            // One of the server followed that the user asked for is theirs to remove.
            let asked_for =
                existing.info.managed_by == ManagedBy::Followed && existing.manifest.on_devices.on_request();
            if existing.info.managed_by != ManagedBy::Ui && !asked_for {
                return Err(HostError::Conflict(elsewhere(id, existing.info.managed_by)));
            }
            inner.plugins.remove(id);
            (inner.registry.clone(), inner.store.clone(), inner.plugins_storage.clone())
        };

        if let Some(r) = registry {
            r.unreserve_wasm(id);
            r.forget(id);
        }
        let mut left = vec![];
        if let Some(s) = store
            && let Err(e) = s.forget_plugin(id).await
        {
            left.push(format!("its stored data: {e}"));
        }
        if let Some(dir) = storage_dir {
            let file = format!("{id}.wasm");
            match tokio::fs::remove_file(dir.join(&file)).await {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => left.push(format!("{file}: {e}")),
                _ => {}
            }
        }
        if !left.is_empty() {
            return Err(HostError::Failed(format!("{id} stopped, but not all of it was removed: {}", left.join("; "))));
        }
        tracing::info!(plugin = %id, "hosted wasm plugin uninstalled");
        Ok(true)
    }

    async fn load_from_dir(&self, dir: &Path) {
        let Ok(mut rd) = tokio::fs::read_dir(dir).await else {
            let msg = format!("couldn't read PALANTARR_PLUGINS_DIR {}", dir.display());
            tracing::warn!("{msg}");
            self.inner.lock().await.errors.push((dir.display().to_string(), msg));
            return;
        };
        let mut modules = vec![];
        while let Ok(Some(entry)) = rd.next_entry().await {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("wasm") {
                modules.push(path);
            }
        }
        stream::iter(modules)
            .for_each_concurrent(LOADS_AT_ONCE, |path| async move {
                let req = HostInstallRequest::wasm("", path_to_file_url(&path));
                if let Err(e) = self.install_managed(req, ManagedBy::Disk, false, Signature::Checked).await {
                    let msg = format!("{e:?}");
                    tracing::error!(path = %path.display(), error = %msg, "failed to load wasm plugin from disk");
                    self.inner.lock().await.errors.push((path.display().to_string(), msg));
                }
            })
            .await;
    }

    /// The plugins installed from the app, by their install records: each
    /// module from disk, or fetched again from its source when the disk
    /// doesn't hold the record's (missing, or another); either held to its
    /// record's hash.
    async fn load_persisted(&self, dir: &Path) {
        let (store, http, policy, follows) = {
            let inner = self.inner.lock().await;
            (
                inner.store.clone(),
                inner.registry.as_ref().map(|r| r.http().clone()).unwrap_or_default(),
                inner.sig_policy,
                inner.follows.clone(),
            )
        };
        let Some(store) = store else { return };
        let records = match store.hosted_plugins().await {
            Ok(records) => records,
            Err(e) => {
                let msg = format!("couldn't read the installed plugins' records: {e}");
                tracing::error!("{msg}");
                self.inner.lock().await.errors.push(("installed plugins".into(), msg));
                return;
            }
        };
        let theirs = |r: &InstallRecord| r.managed_by == managed_by_str(ManagedBy::Followed);
        let still = |r: &InstallRecord| {
            follows.as_ref().is_some_and(|server| r.source == format!("{server}{}", crate::modules::path(&r.id)))
        };
        for gone in records.iter().filter(|r| theirs(r) && !still(r)) {
            self.let_go(dir, &store, gone).await;
        }
        // Declarative plugins are reconciled from PALANTARR_PLUGINS next.
        let installed =
            records.into_iter().filter(|r| r.managed_by == managed_by_str(ManagedBy::Ui) || (theirs(r) && still(r)));
        stream::iter(installed)
            .for_each_concurrent(LOADS_AT_ONCE, |record| {
                let (store, http) = (&store, &http);
                async move {
                    if let Err(msg) = self.load_installed(dir, store, http, policy, &record).await {
                        self.inner.lock().await.errors.push((record.id, msg));
                    }
                }
            })
            .await;
    }

    /// The plugin installed from the app that `record` is, started again:
    /// its module from `dir`, or fetched again when that isn't the
    /// record's (one of the server followed, by the next pass).
    async fn load_installed(
        &self,
        dir: &Path,
        store: &Store,
        http: &reqwest::Client,
        policy: crate::signing::SignaturePolicy,
        record: &InstallRecord,
    ) -> Result<(), String> {
        let trust = store.plugin_trust(&record.id).await.map_err(|e| {
            tracing::error!(plugin = %record.id, error = %e, "its trust can't be read: not started again");
            format!("what's kept of its signature can't be read: {e}")
        })?;
        let signature = policy
            .kept(&record.id, &record.source, trust.as_ref())
            .map(|kept| kept.map_or(Signature::Checked, Signature::Kept))
            .inspect_err(|msg| {
                tracing::error!(plugin = %record.id, error = %msg, "not started again");
            })?;
        let path = dir.join(format!("{}.wasm", record.id));
        let managed_by =
            if record.managed_by == managed_by_str(ManagedBy::Followed) { ManagedBy::Followed } else { ManagedBy::Ui };
        if !holds_module(&path, record).await {
            if managed_by == ManagedBy::Followed {
                tracing::warn!(plugin = %record.id, "its module is missing or not its record's: taken from the server again");
                return Ok(());
            }
            tracing::warn!(plugin = %record.id, "its module is missing or not its record's: fetching it again");
            restore_module(&path, record, http).await.inspect_err(|msg| {
                tracing::error!(plugin = %record.id, error = %msg, "couldn't fetch its module again");
            })?;
        }
        let req = HostInstallRequest {
            sha256: Some(record.sha256.clone()),
            ..HostInstallRequest::wasm(record.id.clone(), path_to_file_url(&path))
        };
        self.install_managed(req, managed_by, false, signature).await.map(|_| ()).map_err(|e| {
            let msg = format!("{e:?}");
            tracing::error!(plugin = %record.id, error = %msg, "failed to reload persisted wasm plugin");
            msg
        })
    }

    async fn reconcile_declarative(&self, specs: &[String], index_urls: &[String]) {
        let http = self.inner.lock().await.registry.as_ref().map(|r| r.http().clone()).unwrap_or_default();
        // The first index that can be read.
        let mut indexes = vec![];
        for url in index_urls {
            match crate::plugin_index::load(&http, url).await {
                Ok(loaded) => {
                    indexes.push(loaded);
                    break;
                }
                Err(e) => tracing::warn!(%url, error = %e, "a registry index can't be read: the next is tried"),
            }
        }

        let indexes = &indexes;
        stream::iter(specs)
            .for_each_concurrent(LOADS_AT_ONCE, |spec| async move {
                let resolved = if let Some((id, source)) = spec.split_once('=') {
                    Ok(HostInstallRequest::wasm(id.trim(), source.trim()))
                } else {
                    // Declared by the deployment: the server's signature policy decides.
                    crate::plugin_index::resolve(indexes, spec, palantarr_sdk::index::Artifact::Wasm)
                        .map(|req| HostInstallRequest { require_signature: None, ..req })
                };
                let failed = match resolved {
                    Ok(req) => self
                        .install_managed(req, ManagedBy::Declarative, true, Signature::Checked)
                        .await
                        .err()
                        .map(|e| (format!("{e:?}"), "failed to load declarative wasm plugin")),
                    Err(msg) => Some((msg, "couldn't resolve declarative wasm plugin")),
                };
                if let Some((msg, what)) = failed {
                    tracing::error!(spec = %spec, error = %msg, "{what}");
                    self.inner.lock().await.errors.push((spec.clone(), msg));
                }
            })
            .await;
    }
}

/// Why an install that isn't the app's own can't be changed in it.
fn elsewhere(id: &str, managed_by: ManagedBy) -> String {
    match managed_by {
        ManagedBy::Followed => {
            format!("{id} comes from the server this device keeps a copy of, and goes with the copy")
        }
        _ => format!("{id} is managed by {}: change it in your configuration", managed_by_str(managed_by)),
    }
}

/// A plugin running, not yet in its place.
struct Started {
    manifest: Manifest,
    url: String,
    ctx: Arc<RwLock<BridgeContext>>,
    stop: oneshot::Sender<()>,
}

struct RunningWasm {
    info: HostedPlugin,
    manifest: Manifest,
    ctx: Arc<RwLock<BridgeContext>>,
    /// Where its module is kept, if it is.
    file: Option<PathBuf>,
    stop: Option<oneshot::Sender<()>>,
}

impl Drop for RunningWasm {
    fn drop(&mut self) {
        if let Some(tx) = self.stop.take() {
            let _ = tx.send(());
        }
    }
}

#[derive(Default)]
struct Inner {
    enabled: bool,
    engine: Option<Engine>,
    registry: Option<Registry>,
    store: Option<Store>,
    sealer: Option<crate::secrets::Sealer>,
    sig_policy: crate::signing::SignaturePolicy,
    server_plugin_url: Option<String>,
    call_timeout: Duration,
    plugins_storage: Option<PathBuf>,
    /// Compiled modules kept between starts: beside the plugins' own,
    /// sealed with the deployment's key; none without either.
    compiled: Option<compiled::Kept>,
    plugins: HashMap<String, RunningWasm>,
    errors: Vec<(String, String)>,
    /// The server followed ([`HostConfig::follows`]).
    follows: Option<String>,
    _ticker: Option<deadline::Ticker>,
}
