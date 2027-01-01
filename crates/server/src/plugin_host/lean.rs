//! The lean build's plugin host: always disabled, refusing what needs one.

use std::collections::BTreeMap;

use palantarr_sdk::{HostInstallRequest, HostMode, HostStatus, HostedPlugin, Manifest};
use palantarr_store::Store;

use super::{FollowedModule, HostConfig, HostError, HostedModule, LEAN_BUILD_ERROR, check_startup};
use crate::registry::Registry;

#[derive(Clone, Default)]
pub struct PluginHost;

impl PluginHost {
    pub fn disabled() -> Self {
        PluginHost
    }

    pub async fn start(_cfg: HostConfig, _registry: Registry, _store: Store) -> Result<Self, String> {
        check_startup(&_cfg)?;
        Ok(PluginHost)
    }

    pub fn is_enabled(&self) -> bool {
        false
    }

    pub async fn status(&self) -> HostStatus {
        HostStatus {
            enabled: false,
            mode: HostMode::Disabled,
            plugins_dir: None,
            plugins: vec![],
            provided_pods: vec![],
        }
    }

    pub async fn install(&self, _req: HostInstallRequest) -> Result<HostedPlugin, HostError> {
        Err(HostError::Disabled(LEAN_BUILD_ERROR.into()))
    }

    pub async fn install_followed<Done>(
        &self,
        _m: FollowedModule,
        _before: impl FnOnce(Manifest) -> Done + Send,
    ) -> Result<HostedPlugin, HostError>
    where
        Done: Future<Output = Result<(), String>> + Send,
    {
        Err(HostError::Disabled(LEAN_BUILD_ERROR.into()))
    }

    pub async fn followed(&self) -> BTreeMap<String, String> {
        BTreeMap::new()
    }

    pub async fn not_followed(&self, _id: &str) -> Option<String> {
        Some(LEAN_BUILD_ERROR.into())
    }

    pub async fn module(&self, _id: &str) -> Option<HostedModule> {
        None
    }

    pub async fn uninstall(&self, _id: &str) -> Result<bool, HostError> {
        Err(HostError::Disabled(LEAN_BUILD_ERROR.into()))
    }

    pub async fn errors(&self) -> Vec<(String, String)> {
        vec![]
    }

    pub async fn refresh_plugin(&self, _id: &str) {}
}
