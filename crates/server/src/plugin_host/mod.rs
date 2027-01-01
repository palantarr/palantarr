//! Optional in-process WebAssembly (WASI 0.2 `wasi:http/incoming-handler`)
//! plugin host.
//!
//! Compiled in only when the `plugin-host` cargo feature is enabled
//! (`palantarr-server-wasm`). The lean `palantarr-server` build keeps zero
//! Wasmtime dependencies and refuses to start if `PALANTARR_PLUGIN_HOST=true`,
//! `PALANTARR_PLUGINS`, or `PALANTARR_PLUGINS_DIR` is set.

#[cfg(not(feature = "plugin-host"))]
mod lean;
#[cfg(feature = "plugin-host")]
mod wasm;

use std::path::PathBuf;

use palantarr_sdk::{HostInstallRequest, HostStatus, HostedPlugin, index::Artifact};

#[cfg(not(feature = "plugin-host"))]
pub use self::lean::PluginHost;
#[cfg(feature = "plugin-host")]
pub use self::wasm::PluginHost;

/// Returned when a lean build (compiled without `plugin-host`) is asked to
/// enable or call the in-process WebAssembly plugin host.
pub const LEAN_BUILD_ERROR: &str = "this build has no plugin host: use the palantarr-server-wasm image";

/// Why a plugin-host operation failed.
#[derive(Debug)]
pub enum HostError {
    Disabled(String),
    BadRequest(String),
    Conflict(String),
    NotFound(String),
    Failed(String),
}

impl std::fmt::Display for HostError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (HostError::Disabled(m)
        | HostError::BadRequest(m)
        | HostError::Conflict(m)
        | HostError::NotFound(m)
        | HostError::Failed(m)) = self;
        f.write_str(m)
    }
}

/// The host installs `.wasm` plugins while it's on; off (or in a lean
/// build), it refuses, saying why.
#[async_trait::async_trait]
impl crate::installer::Installer for PluginHost {
    fn artifact(&self) -> Option<Artifact> {
        self.is_enabled().then_some(Artifact::Wasm)
    }

    async fn status(&self) -> Result<HostStatus, String> {
        Ok(PluginHost::status(self).await)
    }

    async fn install(&self, req: HostInstallRequest) -> Result<HostedPlugin, HostError> {
        PluginHost::install(self, req).await
    }

    async fn uninstall(&self, id: &str) -> Result<bool, HostError> {
        PluginHost::uninstall(self, id).await
    }

    async fn health(&self) -> Result<String, String> {
        if !self.is_enabled() {
            return Ok("Disabled (distributed mode)".into());
        }
        let errors = self.errors().await;
        if !errors.is_empty() {
            let summary: Vec<String> = errors.iter().map(|(k, v)| format!("{k}: {v}")).collect();
            return Err(format!("{} plugin(s) failed to load: {}", errors.len(), summary.join("; ")));
        }
        let hosted = PluginHost::status(self).await.plugins.len();
        let hosted = crate::installer::counted(hosted, "no plugins hosted yet", "1 plugin hosted", "plugins hosted");
        Ok(format!("Enabled (in-process Wasm, {hosted})"))
    }
}

/// A plugin's module as the server a device follows handed it over.
#[derive(Debug)]
pub struct FollowedModule {
    pub id: String,
    /// Where it is there.
    pub source: String,
    /// What it must be: its SHA-256, hex.
    pub sha256: String,
    pub bytes: Vec<u8>,
}

/// The module a hosted plugin runs.
#[derive(Clone, Debug)]
pub struct HostedModule {
    /// Its SHA-256, hex.
    pub sha256: String,
    /// Where it's kept, if it is.
    pub file: Option<PathBuf>,
}

/// Startup configuration for the in-process plugin host.
#[derive(Clone, Default)]
pub struct HostConfig {
    /// Whether `PALANTARR_PLUGIN_HOST=true` (or declarative/dir plugins requested it).
    pub enabled: bool,
    /// Writable directory for persisted UI / declarative `.wasm` artifacts (`<data_dir>/plugins`).
    pub data_dir: Option<PathBuf>,
    /// Optional read-only directory of pre-mounted `.wasm` plugins (`PALANTARR_PLUGINS_DIR`).
    pub plugins_dir: Option<PathBuf>,
    /// Declarative plugin specs from `PALANTARR_PLUGINS` (`id`, `id@version`, or `id=ref`).
    pub declarative: Vec<String>,
    /// Registry index URLs to resolve `id` / `id@version` against.
    pub index_urls: Vec<String>,
    /// Loopback URL of this server's plugin API (`http://127.0.0.1:<PLUGIN_PORT>`),
    /// passed to hosted `.wasm` plugins so they can call `/api/v1/...` and storage.
    pub server_plugin_url: Option<String>,
    /// Optional secret sealer so hosted `.wasm` plugins receive decrypted stored secrets.
    pub sealer: Option<crate::secrets::Sealer>,
    /// Keyless cosign signature verification policy (`PALANTARR_VERIFY_SIGNATURES`).
    pub sig_policy: crate::signing::SignaturePolicy,
    /// How long one call to a hosted plugin may take, waiting included
    /// (`None`: [`CALL_TIMEOUT`]).
    pub call_timeout: Option<std::time::Duration>,
    /// The server this one follows: only plugins taken from it start again.
    pub follows: Option<String>,
}

/// How long one call to a hosted plugin may take by default, its own
/// requests' waits included.
pub const CALL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

impl std::fmt::Debug for HostConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostConfig")
            .field("enabled", &self.enabled)
            .field("data_dir", &self.data_dir)
            .field("plugins_dir", &self.plugins_dir)
            .field("declarative", &self.declarative)
            .field("index_urls", &self.index_urls)
            .field("server_plugin_url", &self.server_plugin_url)
            .field("has_sealer", &self.sealer.is_some())
            .finish()
    }
}

impl HostConfig {
    /// Parses `PALANTARR_PLUGIN_HOST`, `PALANTARR_PLUGINS`, and `PALANTARR_PLUGINS_DIR`.
    pub fn from_env(data_dir: Option<PathBuf>) -> Self {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        let declarative: Vec<String> = var("PALANTARR_PLUGINS")
            .map(|v| v.split([',', '\n']).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect())
            .unwrap_or_default();
        let plugins_dir = var("PALANTARR_PLUGINS_DIR").map(PathBuf::from);
        let explicit =
            var("PALANTARR_PLUGIN_HOST").map(|v| matches!(v.to_ascii_lowercase().as_str(), "true" | "1" | "yes"));
        let enabled = match explicit {
            Some(v) => v,
            None => !declarative.is_empty() || plugins_dir.is_some(),
        };
        let index_urls = crate::plugin_index::urls_from_env();
        HostConfig {
            enabled,
            data_dir,
            plugins_dir,
            declarative,
            index_urls,
            server_plugin_url: None,
            sealer: None,
            sig_policy: crate::signing::SignaturePolicy::from_env(),
            call_timeout: None,
            follows: None,
        }
    }

    /// True if any plugin-host env var asked for in-process hosting.
    pub fn requested(&self) -> bool {
        self.enabled || !self.declarative.is_empty() || self.plugins_dir.is_some()
    }
}

/// Checks whether this binary can satisfy `cfg`. Lean builds fail fast when
/// the operator asked for in-process plugins.
pub fn check_startup(cfg: &HostConfig) -> Result<(), String> {
    #[cfg(not(feature = "plugin-host"))]
    {
        if cfg.requested() {
            return Err(LEAN_BUILD_ERROR.into());
        }
        Ok(())
    }
    #[cfg(feature = "plugin-host")]
    {
        let _ = cfg;
        Ok(())
    }
}
