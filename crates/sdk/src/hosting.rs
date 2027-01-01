//! Installing and hosting plugins: where one comes from, how it runs, and
//! what the host reports.

use serde::{Deserialize, Serialize};

use crate::Manifest;

/// How a plugin is deployed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum InstallKind {
    /// Deployed via the `palantarr-plugin` Helm chart (imperatively or via
    /// GitOps).
    Helm,
    /// Deployed as a Docker Compose service.
    Compose,
    /// Loaded in-process by `palantarr-server-wasm` as a WebAssembly component.
    Wasm,
    /// Deployed in Kubernetes by the opt-in in-cluster installer.
    Kubernetes,
    /// A deployment kind from a newer contract.
    #[serde(other)]
    Unknown,
}

/// How a plugin was deployed, as reported when registering: used to tailor
/// update and uninstall instructions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct InstallSource {
    /// How the plugin is run.
    pub kind: InstallKind,
    /// Helm release name (for `helm`), Compose service name (for `compose`),
    /// or how a `.wasm` plugin is managed (`ui`, `declarative`, `disk`,
    /// `followed`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Kubernetes namespace (for `helm`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
}

impl InstallSource {
    /// A WebAssembly plugin loaded in-process by `palantarr-server-wasm`.
    pub fn wasm(managed_by: impl Into<String>) -> Self {
        InstallSource { kind: InstallKind::Wasm, name: Some(managed_by.into()), namespace: None }
    }

    /// A plugin deployed in Kubernetes by the opt-in in-cluster installer.
    pub fn kubernetes(name: impl Into<String>, namespace: Option<String>) -> Self {
        InstallSource { kind: InstallKind::Kubernetes, name: Some(name.into()), namespace }
    }
}

/// Whether the server can install and manage plugins directly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum HostMode {
    Disabled,
    Wasm,
    Kubernetes,
    #[serde(other)]
    Unknown,
}

/// How an in-process `.wasm` plugin is managed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ManagedBy {
    /// Installed through the Plugins page (stored under `/data/plugins/`).
    Ui,
    /// Reconciled on startup from `PALANTARR_PLUGINS` (locked in the UI).
    Declarative,
    /// Pre-mounted on disk under `PALANTARR_PLUGINS_DIR` (read-only).
    Disk,
    /// Taken from the server a device follows (`Manifest::on_devices`),
    /// and kept as it is there.
    Followed,
    #[serde(other)]
    Unknown,
}

/// One WebAssembly plugin currently hosted in-process.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct HostedPlugin {
    pub id: String,
    pub version: String,
    /// OCI reference, URL, or file path the `.wasm` component came from.
    pub source: String,
    /// `sha256:<hex>` digest of the loaded `.wasm` binary.
    pub sha256: String,
    pub managed_by: ManagedBy,
}

/// `GET /api/v1/host`: whether the in-process plugin host is active, and what
/// it is currently running.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct HostStatus {
    pub enabled: bool,
    pub mode: HostMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugins_dir: Option<String>,
    #[serde(default)]
    pub plugins: Vec<HostedPlugin>,
    /// With `kubernetes`: the plugins the deployment gives a pod of their
    /// own (folders, shared memory, limits), by id. Any other's is the plain
    /// one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub provided_pods: Vec<String>,
}

/// `GET /api/v1/host/index` (plugin port): the registry index the server's
/// build carries, a release's naming the release's own plugins. For a plugin
/// that lists registries and, hosted as a component, has no files.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CarriedIndex {
    /// The server's build: a release's version (`1.2.0`), or another's name.
    pub version: String,
    /// The index, as its YAML text.
    pub index: String,
}

/// Expected keyless cosign OIDC signer for an OCI plugin artifact.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ExpectedSigner {
    /// Expected OIDC issuer URL (e.g. `https://token.actions.githubusercontent.com`).
    pub issuer: String,
    /// Expected certificate SAN URI or glob pattern.
    pub identity: String,
    /// The repository the signed artifact must be built from: the
    /// certificate's source repository URI (Fulcio's
    /// `1.3.6.1.4.1.57264.1.12`), exactly. The identity names the workflow
    /// that signed, which another repository can call: this names whose
    /// build it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_repository: Option<String>,
    /// The ref it must be built from (`1.3.6.1.4.1.57264.1.14`, e.g.
    /// `refs/heads/main`), a pattern as `identity` is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_ref: Option<String>,
}

impl ExpectedSigner {
    /// A signer held to its issuer and identity alone.
    pub fn new(issuer: impl Into<String>, identity: impl Into<String>) -> Self {
        ExpectedSigner { issuer: issuer.into(), identity: identity.into(), source_repository: None, source_ref: None }
    }
}

/// Admin UI isolation preference for a plugin's screens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum PluginUiMode {
    /// In-app when signed, framed when unsigned.
    #[default]
    Default,
    /// Always run screens in-app (same-origin web component).
    InApp,
    /// Always run screens in a sandboxed iframe.
    Framed,
}

/// Signature verification and UI isolation state for one plugin.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PluginTrustView {
    pub signed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issuer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    pub ui_mode: PluginUiMode,
    pub effective_in_app: bool,
    /// Signed by a signer the deployment trusts: only then does a signature
    /// earn the in-app default (and the origins it declares).
    #[serde(default)]
    pub trusted_signer: bool,
}

/// `POST /api/v1/host/install`: fetch, verify and load a `.wasm` plugin in
/// process (or deploy its container image when `HostMode::Kubernetes` is on).
/// [`Self::wasm`] or [`Self::image`], the rest filled in over it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct HostInstallRequest {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// OCI reference (`ghcr.io/...`), `https://` URL, or `file://` path (in-process Wasm mode).
    #[serde(default)]
    pub wasm: String,
    /// Container image reference (`ghcr.io/...:tag`, Kubernetes installer mode).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// Optional expected `sha256:<hex>` digest for `wasm`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// Optional expected cosign OIDC signer from the registry index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signer: Option<ExpectedSigner>,
    /// Whether to require a verified signature (`None` follows server policy).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub require_signature: Option<bool>,
    /// Permissions the admin approved as it was installed: acting ones
    /// (`acts-with.<permission>`) and capabilities it needs. What it asks for
    /// beyond these waits for an admin's approval.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub approve: Vec<String>,
    /// Taken from a registry's index (`index::install_request`): fetched
    /// from the public internet only, never from a file or this machine.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub listed: bool,
}

impl HostInstallRequest {
    /// Plugin `id`'s WebAssembly component, from `wasm`.
    pub fn wasm(id: impl Into<String>, wasm: impl Into<String>) -> Self {
        Self { id: id.into(), wasm: wasm.into(), ..Self::default() }
    }

    /// Plugin `id`'s container `image`.
    pub fn image(id: impl Into<String>, image: impl Into<String>) -> Self {
        Self { id: id.into(), image: Some(image.into()), ..Self::default() }
    }
}

/// A live plugin, as `GET /api/v1/plugins` lists it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LivePlugin {
    #[serde(flatten)]
    pub manifest: Manifest,
    /// Seconds since it last registered (its heartbeat).
    #[serde(default)]
    pub last_seen_secs: u64,
    /// How this plugin was deployed, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install: Option<InstallSource>,
    /// Whether it's signed, and by a signer the deployment trusts: what the
    /// server tells someone who may manage plugins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trust: Option<PluginTrustView>,
    /// Why it's off, and where an admin turns it on: absent when it's on.
    /// One off adds nothing to the app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub off: Option<String>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::Registration;

    use super::*;

    #[test]
    fn install_source_is_optional_and_tolerates_unknown_kinds() {
        let old: Registration = serde_json::from_value(json!({"url": "http://p:8080"})).unwrap();
        assert_eq!(old.install, None);
        assert_eq!(serde_json::to_value(&old).unwrap(), json!({"url": "http://p:8080"}));

        let future: InstallSource = serde_json::from_value(json!({"kind": "nomad", "name": "demo"})).unwrap();
        assert_eq!(future.kind, InstallKind::Unknown);
        assert_eq!(future.name.as_deref(), Some("demo"));
        assert_eq!(future.namespace, None);
    }
}
