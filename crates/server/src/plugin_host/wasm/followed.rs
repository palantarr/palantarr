//! Plugins taken from the server a device follows
//! ([`ManagedBy::Followed`]): run in the sandbox as any hosted plugin is,
//! gaining nothing by it.
//!
//! What such a plugin may do is what any plugin with nothing approved may:
//! answer this device's server, and call its plugin API as the user it's
//! asked by, with their everyday permissions. Everything else waits for the
//! user here, as for a plugin of their own: what it needs, acts with, hears
//! and runs (the broker's grants), its services (`Registry::admitted`), a
//! folder or an address of their network (its settings). And unlike one of
//! their own, the hosts its manifest names open nothing
//! (`context::sync_plugin_context`). Its screens are framed: a module from
//! a server has no signature to check, so it's recorded unsigned.

use std::{collections::BTreeMap, path::Path};

use palantarr_sdk::{HostedPlugin, ManagedBy, Manifest};
use palantarr_store::{Store, hosted_plugins::HostedPlugin as InstallRecord};

use super::{
    PluginHost,
    install::{Fetched, hash_is, managed_by_str, mismatch, sha256_hex},
};
use crate::plugin_host::{FollowedModule, HostError, HostedModule};

impl PluginHost {
    /// Runs `m`, held to its digest, unless the user has one of their own
    /// by its id ([`PluginHost::not_followed`]), or strict signature checks
    /// need what it can't show. An earlier one of its id from the server is
    /// replaced, once `before`, given the new one's manifest, is done.
    pub async fn install_followed<Done>(
        &self,
        m: FollowedModule,
        before: impl FnOnce(Manifest) -> Done + Send,
    ) -> Result<HostedPlugin, HostError>
    where
        Done: Future<Output = Result<(), String>> + Send,
    {
        let deps = self.deps().await?;
        deps.sig_policy.followed(&m.id).map_err(HostError::BadRequest)?;
        let sha = sha256_hex(&m.bytes);
        if !hash_is(&sha, &m.sha256) {
            return Err(HostError::BadRequest(mismatch(&m.sha256)));
        }
        let fetched =
            Fetched { fetch_from: m.source.clone(), source: m.source, verified: None, bytes: m.bytes, sha, file: None };
        let started = self.begin(&deps, &fetched, &m.id, ManagedBy::Followed).await?;
        if let Err(why) = before(started.manifest.clone()).await {
            let _ = started.stop.send(());
            return Err(HostError::Failed(why));
        }
        self.settle(deps, fetched, started, ManagedBy::Followed, true).await
    }

    /// The digest (hex) of each plugin running from the server followed, by id.
    pub async fn followed(&self) -> BTreeMap<String, String> {
        let inner = self.inner.lock().await;
        let theirs = inner.plugins.values().filter(|r| r.info.managed_by == ManagedBy::Followed);
        theirs.map(|r| (r.info.id.clone(), bare(&r.info.sha256))).collect()
    }

    /// Why plugin `id` isn't the followed server's to put here: the user has
    /// one of their own, running, installed, or known from before. None when
    /// there's none, or it came from the server.
    pub async fn not_followed(&self, id: &str) -> Option<String> {
        let (running, store, registry) = {
            let inner = self.inner.lock().await;
            (inner.plugins.get(id).map(|r| r.info.managed_by), inner.store.clone()?, inner.registry.clone()?)
        };
        let own = || format!("{id} is this device's own: the server's doesn't replace it");
        if let Some(managed_by) = running {
            return (managed_by != ManagedBy::Followed).then(own);
        }
        match store.hosted_plugins().await {
            Err(e) => Some(format!("what's installed here can't be read: {e}")),
            Ok(records) => match records.iter().find(|r| r.id == id) {
                Some(r) => (r.managed_by != managed_by_str(ManagedBy::Followed)).then(own),
                None => (registry.find(id).is_some() || registry.recalled(id).is_some()).then(own),
            },
        }
    }

    /// The module the hosted plugin `id` runs, for a device; none when it
    /// isn't hosted.
    pub async fn module(&self, id: &str) -> Option<HostedModule> {
        let inner = self.inner.lock().await;
        let r = inner.plugins.get(id)?;
        Some(HostedModule { sha256: bare(&r.info.sha256), file: r.file.clone() })
    }

    /// Lets go of a plugin `record`ed as the server's when that server isn't
    /// followed any more: before any is started. What the user's documents
    /// in it hold stays.
    pub(super) async fn let_go(&self, dir: &Path, store: &Store, record: &InstallRecord) {
        let file = dir.join(format!("{}.wasm", record.id));
        let removed = match tokio::fs::remove_file(&file).await {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("{}: {e}", file.display())),
            _ => store.forget_install(&record.id).await.map_err(|e| e.to_string()),
        };
        match removed {
            Ok(()) => tracing::info!(plugin = %record.id, "a plugin of a server no longer followed removed"),
            Err(error) => {
                tracing::error!(plugin = %record.id, %error, "a plugin of a server no longer followed not removed: not started");
                self.inner.lock().await.errors.push((record.id.clone(), error));
            }
        }
    }
}

/// `sha256:<hex>`'s hex.
fn bare(digest: &str) -> String {
    digest.strip_prefix("sha256:").unwrap_or(digest).to_owned()
}
