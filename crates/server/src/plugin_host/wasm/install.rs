//! Installing a hosted plugin: its module fetched and checked, its install
//! kept for the next start, and the plugin kept registered.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
    time::Duration,
};

use palantarr_sdk::{API_VERSION, HostInstallRequest, InstallSource, ManagedBy, Manifest, REGISTER_EVERY_SECS};
use palantarr_store::{Store, hosted_plugins::HostedPlugin as InstallRecord};
use sha2::{Digest, Sha256};
use tokio::sync::oneshot;
use wasmtime::Engine;

use super::{Inner, bridge::BridgeContext, context::sync_plugin_context};
use crate::{plugin_host::HostError, registry::Registry, signing::VerifiedSignature};

/// What an install needs from the host, taken under its lock.
#[derive(Clone)]
pub(super) struct InstallDeps {
    pub(super) engine: Engine,
    pub(super) registry: Registry,
    pub(super) store: Store,
    pub(super) sealer: Option<crate::secrets::Sealer>,
    pub(super) sig_policy: crate::signing::SignaturePolicy,
    pub(super) server_plugin_url: Option<String>,
    pub(super) storage_dir: Option<PathBuf>,
    pub(super) call_timeout: Duration,
    /// Where compiled modules are kept between starts.
    pub(super) compiled: Option<super::compiled::Kept>,
}

impl InstallDeps {
    pub(super) fn of(inner: &Inner) -> Result<Self, HostError> {
        Ok(InstallDeps {
            engine: inner.engine.clone().ok_or_else(|| HostError::Failed("no wasm engine".into()))?,
            registry: inner.registry.clone().ok_or_else(|| HostError::Failed("no registry".into()))?,
            store: inner.store.clone().ok_or_else(|| HostError::Failed("no store".into()))?,
            sealer: inner.sealer.clone(),
            sig_policy: inner.sig_policy,
            server_plugin_url: inner.server_plugin_url.clone(),
            storage_dir: inner.plugins_storage.clone(),
            call_timeout: inner.call_timeout,
            compiled: inner.compiled.clone(),
        })
    }

    /// [`sync_plugin_context`] for `manifest`'s bridge.
    pub(super) async fn sync(
        &self,
        manifest: &Manifest,
        managed_by: ManagedBy,
        ctx: &Arc<RwLock<BridgeContext>>,
    ) -> BTreeMap<String, palantarr_sdk::SettingSource> {
        sync_plugin_context(
            manifest,
            managed_by,
            &self.store,
            self.sealer.as_ref(),
            &self.registry,
            self.server_plugin_url.as_deref(),
            ctx,
        )
        .await
    }
}

/// What an install's signature takes.
pub(super) enum Signature {
    /// What the server's signature policy asks of its source.
    Checked,
    /// Verified when it was installed: a module started again from its
    /// install record ([`crate::signing::SignaturePolicy::kept`]).
    Kept(VerifiedSignature),
}

/// A module fetched to install: its signature checked if it's checked,
/// its size and any digest asked for held to.
pub(super) struct Fetched {
    pub(super) source: String,
    /// What was verified, by its digest: not whatever the tag points at now.
    pub(super) fetch_from: String,
    pub(super) verified: Option<crate::signing::VerifiedSignature>,
    pub(super) bytes: Vec<u8>,
    pub(super) sha: String,
    /// Where it was read from, if it's on this machine.
    pub(super) file: Option<PathBuf>,
}

impl Fetched {
    /// What it is and who signed it, kept before it runs: a plugin never
    /// runs on a record that wasn't written, nor one an earlier install of
    /// its id left (unverified, it's recorded unsigned). Where its module is
    /// kept, if it is.
    pub(super) async fn keep(
        &self,
        deps: &InstallDeps,
        id: &str,
        persist: bool,
        managed_by: ManagedBy,
    ) -> Result<Option<PathBuf>, String> {
        let (signer, digest) = match &self.verified {
            Some(v) => (Some(v.signer()), v.digest.clone()),
            None => (None, format!("sha256:{}", self.sha)),
        };
        deps.store
            .record_plugin_signature(id, signer.as_ref(), Some(&digest))
            .await
            .map_err(|e| format!("recording its signature: {e}"))?;
        if persist && let Some(dir) = &deps.storage_dir {
            // Fetched again from what was verified, by its digest.
            let record = InstallRecord {
                id: id.to_owned(),
                source: self.fetch_from.clone(),
                sha256: self.sha.clone(),
                managed_by: managed_by_str(managed_by).to_owned(),
            };
            return keep_install(&deps.store, dir, &record, &self.bytes).await.map(Some);
        }
        Ok(self.file.clone())
    }
}

pub(super) async fn fetch_checked(
    req: &HostInstallRequest,
    deps: &InstallDeps,
    signature: Signature,
) -> Result<Fetched, HostError> {
    let source = req.wasm.trim().to_owned();
    if source.is_empty() {
        return Err(HostError::BadRequest("wasm source is required".into()));
    }
    // An index's from the public internet only (and never a file: `verified`).
    let http = crate::oci::client_for(req.listed, deps.registry.http());

    let (verified, fetch_from) = match signature {
        Signature::Kept(v) => (Some(v), source.clone()),
        Signature::Checked => {
            // A signature that's checked must hold; one that fails never installs.
            let verified = deps.sig_policy.verified(http, &source, req).await.map_err(HostError::BadRequest)?;
            let from = verified.as_ref().map_or_else(|| source.clone(), |v| crate::signing::pinned(&source, &v.digest));
            (verified, from)
        }
    };
    let bytes = fetch_wasm(&fetch_from, http).await.map_err(HostError::Failed)?;

    let sha = sha256_hex(&bytes);
    if let Some(expected) = req.sha256.as_deref().map(str::trim).filter(|s| !s.is_empty())
        && !hash_is(&sha, expected)
    {
        return Err(HostError::BadRequest(mismatch(expected)));
    }
    let file = fetch_from.strip_prefix("file://").map(decode_file_path);
    Ok(Fetched { source, fetch_from, verified, bytes, sha, file })
}

/// The manifest a module answers with over its bridge at `url`, if it's
/// one this server can run as `expected_id` (any, when empty).
pub(super) async fn probe_manifest(
    registry: &crate::registry::Registry,
    url: &str,
    expected_id: &str,
    managed_by: ManagedBy,
) -> Result<Manifest, HostError> {
    let resp = registry
        .http()
        .get(format!("{url}/{API_VERSION}/manifest"))
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| HostError::BadRequest(format!("plugin failed manifest probe: {e}")))?;
    let manifest: Manifest = crate::body::json(resp, crate::body::PLUGIN_ANSWER_MAX)
        .await
        .map_err(|e| HostError::BadRequest(format!("plugin returned invalid manifest: {e}")))?;
    if manifest.api_version != API_VERSION {
        return Err(HostError::BadRequest(format!(
            "plugin speaks contract {}, this server speaks {API_VERSION}",
            manifest.api_version
        )));
    }
    if let Some((why, _)) = registry.cant_run(&manifest) {
        // Whoever installs one is told; one that starts with the server
        // has nobody there to tell.
        if managed_by != ManagedBy::Ui {
            registry.refuse(&manifest, &why, None);
        }
        return Err(HostError::BadRequest(why));
    }
    let problems = manifest.problems();
    if !problems.is_empty() {
        return Err(HostError::BadRequest(format!("invalid manifest: {}", problems.join("; "))));
    }
    if !expected_id.is_empty() && expected_id != manifest.id {
        return Err(HostError::BadRequest(format!(
            "expected plugin id {expected_id}, but wasm manifest declared {}",
            manifest.id
        )));
    }
    Ok(manifest)
}

/// Registers the hosted plugin at `url` again every
/// [`REGISTER_EVERY_SECS`], until the returned sender fires (or drops),
/// which also stops its bridge (`stop_bridge`).
pub(super) fn keep_registered(
    deps: InstallDeps,
    manifest: Manifest,
    ctx: Arc<RwLock<BridgeContext>>,
    url: String,
    managed_by: ManagedBy,
    stop_bridge: oneshot::Sender<()>,
) -> oneshot::Sender<()> {
    let (hb_stop_tx, mut hb_stop_rx) = oneshot::channel::<()>();
    let (combined_stop_tx, combined_stop_rx) = oneshot::channel::<()>();
    tokio::spawn(async move {
        let _ = combined_stop_rx.await;
        let _ = stop_bridge.send(());
        let _ = hb_stop_tx.send(());
    });
    let managed = managed_by_str(managed_by);
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(REGISTER_EVERY_SECS));
        tick.tick().await; // first tick is immediate; already registered above
        loop {
            tokio::select! {
                _ = tick.tick() => {
                    let sources = deps.sync(&manifest, managed_by, &ctx).await;
                    let registered = deps.registry
                        .register(
                            &url,
                            sources,
                            Some(InstallSource::wasm(managed)),
                            deps.registry.key_of(&manifest.id).as_deref(),
                            Some(&manifest.id),
                        )
                        .await;
                    // Data it couldn't bring forward, it's asked for again.
                    if registered.is_ok()
                        && let Err(e) = crate::data_versions::registered(&deps.store, &deps.registry, &manifest.id).await
                    {
                        tracing::warn!(plugin = %manifest.id, error = %e, "how its stored data stands isn't known");
                    }
                }
                _ = &mut hb_stop_rx => break,
            }
        }
    });
    combined_stop_tx
}

/// Keeps an installed plugin for the next start: its install record in
/// the store, then its module beside the database, so the module is
/// never there without it.
async fn keep_install(store: &Store, dir: &Path, record: &InstallRecord, bytes: &[u8]) -> Result<PathBuf, String> {
    store.record_hosted_plugin(record).await.map_err(|e| format!("recording its install: {e}"))?;
    let at = dir.join(format!("{}.wasm", record.id));
    write_module(&at, bytes).await.map(|()| at)
}

async fn write_module(path: &Path, bytes: &[u8]) -> Result<(), String> {
    tokio::fs::write(path, bytes).await.map_err(|e| format!("writing {}: {e}", path.display()))
}

/// Whether the module at `path` is the one `record` names: not when it's
/// missing, nor when it's another (a backup restored onto a volume the
/// server had already installed that plugin on, from another release).
pub(super) async fn holds_module(path: &Path, record: &InstallRecord) -> bool {
    tokio::fs::read(path).await.is_ok_and(|bytes| hash_is(&sha256_hex(&bytes), &record.sha256))
}

/// A module its record names but the disk doesn't hold (see
/// [`holds_module`]): fetched from its source again, and kept at `path`
/// only if it has the record's hash.
pub(super) async fn restore_module(path: &Path, record: &InstallRecord, http: &reqwest::Client) -> Result<(), String> {
    let bytes = fetch_wasm(&record.source, http).await?;
    let actual = sha256_hex(&bytes);
    if !hash_is(&actual, &record.sha256) {
        return Err(format!("its source no longer has it: {}", mismatch(&record.sha256)));
    }
    write_module(path, &bytes).await
}

pub(super) fn managed_by_str(m: ManagedBy) -> &'static str {
    match m {
        ManagedBy::Ui => "ui",
        ManagedBy::Declarative => "declarative",
        ManagedBy::Disk => "disk",
        ManagedBy::Followed => "followed",
        ManagedBy::Unknown => "unknown",
    }
}

pub(super) fn path_to_file_url(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    if s.starts_with('/') { format!("file://{s}") } else { format!("file:///{s}") }
}

pub(super) fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    hex::encode(digest)
}

/// Whether `actual` (hex) is the digest `expected` names, `sha256:` or not.
pub(super) fn hash_is(actual: &str, expected: &str) -> bool {
    actual.eq_ignore_ascii_case(bare(expected))
}

/// A module that isn't the one `expected` names, said without its own
/// hash: whoever names a file and a digest learns only whether it's that one.
pub(super) fn mismatch(expected: &str) -> String {
    format!("sha256 mismatch: it isn't sha256:{}", bare(expected))
}

fn bare(digest: &str) -> &str {
    digest.strip_prefix("sha256:").unwrap_or(digest)
}

/// Fetches a `.wasm` artifact from `file://`, local path, `http(s)://`, or
/// an OCI registry ref, refused past [`crate::body::WASM_MAX`].
async fn fetch_wasm(source: &str, http: &reqwest::Client) -> Result<Vec<u8>, String> {
    if let Some(rest) = source.strip_prefix("file://") {
        return read_module(&decode_file_path(rest)).await;
    }
    if source.starts_with("http://") || source.starts_with("https://") {
        let resp = http
            .get(source)
            .timeout(Duration::from_secs(60))
            .send()
            .await
            .map_err(|e| format!("fetch {source}: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("fetch {source} returned {}", resp.status()));
        }
        return crate::body::read(resp, crate::body::WASM_MAX).await.map_err(|e| format!("read {source}: {e}"));
    }
    if Path::new(source).is_file() {
        return read_module(Path::new(source)).await;
    }
    crate::oci::pull_wasm(http, "https", source).await
}

/// A module on disk, read no further than [`crate::body::WASM_MAX`].
async fn read_module(path: &Path) -> Result<Vec<u8>, String> {
    use tokio::io::AsyncReadExt as _;
    let max = crate::body::WASM_MAX;
    let file = tokio::fs::File::open(path).await.map_err(|e| format!("read {}: {e}", path.display()))?;
    let mut bytes = Vec::new();
    file.take(max as u64 + 1).read_to_end(&mut bytes).await.map_err(|e| format!("read {}: {e}", path.display()))?;
    if bytes.len() > max {
        return Err(format!("read {}: over {} MiB", path.display(), max >> 20));
    }
    Ok(bytes)
}

fn decode_file_path(rest: &str) -> PathBuf {
    // On Windows `file:///C:/foo` strips to `/C:/foo` — drop the leading `/` before a drive letter.
    let bytes = rest.as_bytes();
    if bytes.len() >= 3 && bytes[0] == b'/' && bytes[1].is_ascii_alphabetic() && bytes[2] == b':' {
        PathBuf::from(&rest[1..])
    } else {
        PathBuf::from(rest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn an_install_is_kept_on_disk_or_fails() {
        let tmp = palantarr_sdk::testing::TempDir::new("persist");
        let dir = tmp.path();
        let store = Store::in_memory().await.unwrap();
        let record = |id: &str| palantarr_store::hosted_plugins::HostedPlugin {
            id: id.into(),
            source: "file:///x.wasm".into(),
            sha256: "ab".into(),
            managed_by: "ui".into(),
        };

        keep_install(&store, dir, &record("kept"), b"module").await.unwrap();
        assert_eq!(tokio::fs::read(dir.join("kept.wasm")).await.unwrap(), b"module");
        assert_eq!(store.hosted_plugins().await.unwrap(), [record("kept")]);

        // Somewhere it can't write: said, not passed over.
        tokio::fs::create_dir_all(dir.join("blocked.wasm")).await.unwrap();
        let err = keep_install(&store, dir, &record("blocked"), b"module").await.unwrap_err();
        assert!(err.contains("blocked.wasm"), "{err}");

        tokio::fs::remove_dir_all(&dir).await.unwrap();
    }

    /// An install's needs, with `store` and the default signature policy.
    fn deps(store: &Store) -> InstallDeps {
        InstallDeps {
            engine: Engine::default(),
            registry: Registry::default(),
            store: store.clone(),
            sealer: None,
            sig_policy: crate::signing::SignaturePolicy::Auto,
            server_plugin_url: None,
            storage_dir: None,
            call_timeout: Duration::from_secs(1),
            compiled: None,
        }
    }

    /// A digest that doesn't match says so, never what the source's is: a
    /// file's hash isn't told to whoever names it.
    #[tokio::test]
    async fn a_digest_mismatch_tells_no_hash() {
        let tmp = palantarr_sdk::testing::TempDir::new("oracle");
        let path = tmp.path().join("secret");
        tokio::fs::write(&path, b"a secret").await.unwrap();
        let store = Store::in_memory().await.unwrap();
        let req = HostInstallRequest {
            sha256: Some(format!("sha256:{}", "0".repeat(64))),
            ..HostInstallRequest::wasm("p", path_to_file_url(&path))
        };
        let Err(HostError::BadRequest(said)) = fetch_checked(&req, &deps(&store), Signature::Checked).await else {
            panic!("a mismatch is refused")
        };
        assert!(said.contains("sha256"), "{said}");
        assert!(!said.contains(&sha256_hex(b"a secret")), "{said}");
    }

    /// An index's artifact is fetched from the public internet only: never
    /// a file, this machine or a private network, by address or by name.
    #[tokio::test]
    async fn a_listed_module_is_fetched_from_the_public_internet_only() {
        let app = axum::Router::new().route("/p.wasm", axum::routing::get(|| async { &b"the module"[..] }));
        let at = palantarr_sdk::testing::serve(app).await;
        let port = at.rsplit(':').next().unwrap().to_owned();
        let tmp = palantarr_sdk::testing::TempDir::new("listed");
        let file = tmp.path().join("p.wasm");
        tokio::fs::write(&file, b"the module").await.unwrap();
        let store = Store::in_memory().await.unwrap();
        let fetch = |wasm: String, listed: bool| {
            let req = HostInstallRequest { listed, ..HostInstallRequest::wasm("p", wasm) };
            let deps = deps(&store);
            async move { fetch_checked(&req, &deps, Signature::Checked).await.map(|f| f.bytes) }
        };
        for local in [format!("{at}/p.wasm"), format!("http://localhost:{port}/p.wasm"), path_to_file_url(&file)] {
            assert!(fetch(local.clone(), true).await.is_err(), "{local}");
            assert_eq!(fetch(local.clone(), false).await.unwrap(), b"the module", "an admin's own: {local}");
        }
        let client = crate::oci::client_for(true, &reqwest::Client::new()).clone();
        let named = client.get(format!("http://localhost:{port}/p.wasm")).send().await.unwrap_err();
        assert!(palantarr_sdk::outbound::failure(named).1.contains("not allowed"), "a name, by where it leads");
    }

    /// A module run unverified (a `PALANTARR_PLUGINS_DIR` file, kept or
    /// not) is recorded unsigned: never signed by a row an earlier install
    /// of that id left.
    #[tokio::test]
    async fn an_unverified_module_never_inherits_an_earlier_signature() {
        let store = Store::in_memory().await.unwrap();
        let deps = deps(&store);
        let signer =
            palantarr_store::plugin_trust::SignedBy { issuer: "https://issuer", identity: "ci", ..Default::default() };
        store.record_plugin_signature("p", Some(&signer), Some("sha256:old")).await.unwrap();
        let fetched = Fetched {
            source: "file:///plugins/p.wasm".into(),
            fetch_from: "file:///plugins/p.wasm".into(),
            verified: None,
            bytes: b"module".to_vec(),
            sha: sha256_hex(b"module"),
            file: None,
        };
        fetched.keep(&deps, "p", false, ManagedBy::Disk).await.unwrap();
        let trust = store.plugin_trust("p").await.unwrap().unwrap();
        assert!(!trust.signed, "{trust:?}");
        assert_eq!(trust.issuer, None);
        assert_eq!(trust.digest, Some(format!("sha256:{}", sha256_hex(b"module"))));
    }

    /// A backup holds the install record, not the module: restored onto a
    /// fresh volume, the module is fetched from its source again, and only
    /// the one its hash names is kept.
    #[tokio::test]
    async fn a_missing_module_is_fetched_again_and_held_to_its_hash() {
        let app = axum::Router::new().route("/books.wasm", axum::routing::get(|| async { &b"the module"[..] }));
        let source = format!("{}/books.wasm", palantarr_sdk::testing::serve(app).await);
        let tmp = palantarr_sdk::testing::TempDir::new("refetch");
        let path = tmp.path().join("books.wasm");
        let record = |sha256: String| palantarr_store::hosted_plugins::HostedPlugin {
            id: "books".into(),
            source: source.clone(),
            sha256,
            managed_by: "ui".into(),
        };
        let http = reqwest::Client::new();

        let wrong = restore_module(&path, &record("0".repeat(64)), &http).await.unwrap_err();
        assert!(wrong.contains("sha256"), "{wrong}");
        assert!(!wrong.contains(&sha256_hex(b"the module")), "tells no hash: {wrong}");
        assert!(!path.exists(), "a module that isn't its record's is never kept");

        restore_module(&path, &record(sha256_hex(b"the module")), &http).await.unwrap();
        assert_eq!(tokio::fs::read(&path).await.unwrap(), b"the module");
    }

    /// One size for a module however it's fetched, and a file past it is
    /// read no further than that.
    #[tokio::test]
    async fn a_module_past_its_size_is_refused_from_anywhere() {
        let over = crate::body::WASM_MAX + 1;
        let tmp = palantarr_sdk::testing::TempDir::new("oversize");
        let path = tmp.path().join("big.wasm");
        tokio::fs::File::create(&path).await.unwrap().set_len(over as u64).await.unwrap();
        let app = axum::Router::new().route("/big.wasm", axum::routing::get(move || async move { vec![0u8; over] }));
        let url = format!("{}/big.wasm", palantarr_sdk::testing::serve(app).await);
        let http = reqwest::Client::new();
        for source in [path_to_file_url(&path), path.to_string_lossy().into_owned(), url] {
            let err = fetch_wasm(&source, &http).await.unwrap_err();
            assert!(err.contains("over 64 MiB"), "{source}: {err}");
        }
    }
}
