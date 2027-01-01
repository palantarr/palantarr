//! What installs plugins from the app: the in-process WebAssembly host
//! (`plugin_host`) or the in-cluster Kubernetes installer (`k8s_installer`),
//! one at a time. The state holds the active one; with neither on, a host
//! that's off answers, refusing installs.

use async_trait::async_trait;
use palantarr_sdk::{HostInstallRequest, HostStatus, HostedPlugin, index::Artifact};

use crate::plugin_host::HostError;

/// Installs, lists and removes the plugins it manages.
#[async_trait]
pub trait Installer: Send + Sync {
    /// What it installs plugins from: none, it installs none (a host that's
    /// off).
    fn artifact(&self) -> Option<Artifact>;

    /// What it manages: unlisted, why.
    async fn status(&self) -> Result<HostStatus, String>;

    /// Installs or updates a plugin.
    async fn install(&self, req: HostInstallRequest) -> Result<HostedPlugin, HostError>;

    /// Removes a plugin it installed: whether there was one.
    async fn uninstall(&self, id: &str) -> Result<bool, HostError>;

    /// For the Doctor: what it is and manages, or what's wrong.
    async fn health(&self) -> Result<String, String>;
}

/// `n` things, as a count a person reads: none, one, or the number.
pub(crate) fn counted(n: usize, none: &str, one: &str, many: &str) -> String {
    match n {
        0 => none.to_owned(),
        1 => one.to_owned(),
        n => format!("{n} {many}"),
    }
}
