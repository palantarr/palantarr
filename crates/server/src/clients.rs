//! palantarr's own apps, one for each kind of device, offered at `/get/` to
//! whoever opens it: each the deployment turned on is fetched from the
//! release of this server's own version, checked, and kept in the data
//! folder, so a restart or a home with no internet goes on offering it.
//!
//! A release lists its apps in [`LISTING`], signed by the workflow that built
//! them ([`signer`]): each one's file, size and SHA-256. Nothing is offered
//! that isn't what a signed listing says, checked as it came and again as the
//! server starts. After an upgrade the last version's stays until the new
//! one is here.
//!
//! What's fetched is the deployment's to say alone (`PALANTARR_CLIENT_*`):
//! the routes are open, and only tell and hand out what's here.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use axum::{
    Json, Router,
    extract::{Path as UrlPath, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use palantarr_doctor::{Check, CheckResult, FixResult, Severity};
use palantarr_sdk::{
    ExpectedSigner,
    disk::{discard, discard_folder},
    sync::Locked as _,
    under_way::to_its_end,
};
use palantarr_store::Store;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use tokio::sync::Notify;

use crate::{
    api::{AppState, error},
    program_downloads::{self, Pin},
    signing,
};

/// A release's listing of its apps, and its signature beside it.
pub const LISTING: &str = "palantarr-clients.json";
pub const SIGNATURE: &str = "palantarr-clients.json.sigstore.json";

/// palantarr's own releases: where each has its files.
const RELEASES: &str = "https://github.com/palantarr/palantarr/releases/download/v{version}";

/// How long after a failure it's tried again, doubled each time up to the
/// last.
const AGAIN: Duration = Duration::from_secs(5 * 60);
const AGAIN_MAX: Duration = Duration::from_secs(6 * 60 * 60);
/// How long a listing or its signature may take.
const LISTING_TIMEOUT: Duration = Duration::from_secs(30);

/// A kind of device palantarr has an app for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Client {
    Android,
    Linux,
    Windows,
    Macos,
}

impl Client {
    pub const ALL: [Client; 4] = [Client::Android, Client::Linux, Client::Windows, Client::Macos];

    /// As its setting, its folder and its address name it.
    fn id(self) -> &'static str {
        match self {
            Client::Android => "android",
            Client::Linux => "linux",
            Client::Windows => "windows",
            Client::Macos => "macos",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Client::Android => "Android",
            Client::Linux => "Linux",
            Client::Windows => "Windows",
            Client::Macos => "Mac",
        }
    }

    /// Its file's type and the extension that goes with it.
    fn kind(self) -> (&'static str, &'static str) {
        match self {
            Client::Android => ("application/vnd.android.package-archive", "apk"),
            Client::Linux => ("application/vnd.appimage", "AppImage"),
            Client::Windows => ("application/vnd.microsoft.portable-executable", "exe"),
            Client::Macos => ("application/x-apple-diskimage", "dmg"),
        }
    }
}

/// The apps the deployment turned on, and where a release's are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub clients: Vec<Client>,
    /// Theirs instead of palantarr's releases, `{version}` in it this
    /// server's: a copy of a release's files.
    pub from: Option<String>,
}

impl Wanted {
    /// `PALANTARR_CLIENT_<CLIENT>_ENABLED` (off unless on) and
    /// `PALANTARR_CLIENTS_FROM`; one it can't read is refused.
    pub fn from_env(var: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let mut clients = vec![];
        for client in Client::ALL {
            let name = format!("PALANTARR_CLIENT_{}_ENABLED", client.id().to_ascii_uppercase());
            if crate::start::flag(&name, var(&name).as_deref())? {
                clients.push(client);
            }
        }
        let from = var("PALANTARR_CLIENTS_FROM").map(|v| v.trim().trim_end_matches('/').to_owned());
        let from = from.filter(|v| !v.is_empty());
        if let Some(url) = &from {
            let read = url::Url::parse(url).map_err(|e| format!("PALANTARR_CLIENTS_FROM={url:?}: {e}"))?;
            if !matches!(read.scheme(), "http" | "https") {
                return Err(format!("PALANTARR_CLIENTS_FROM={url:?}: an http or https address"));
            }
        }
        Ok(Wanted { clients, from })
    }
}

/// Who signs the listing of release `version`: palantarr's own release
/// workflow, run for that version's tag.
pub fn signer(version: &str) -> ExpectedSigner {
    let repository = "https://github.com/palantarr/palantarr";
    ExpectedSigner {
        source_repository: Some(repository.into()),
        source_ref: Some(format!("refs/tags/v{version}")),
        ..ExpectedSigner::new(
            "https://token.actions.githubusercontent.com",
            format!("{repository}/.github/workflows/ci.yml@refs/tags/v{version}"),
        )
    }
}

/// [`LISTING`].
#[derive(Debug, Deserialize)]
struct Listing {
    version: String,
    clients: BTreeMap<String, Listed>,
}

#[derive(Clone, Debug, Deserialize)]
struct Listed {
    file: String,
    #[serde(default)]
    arch: String,
    size: u64,
    sha256: String,
}

/// An app that's here, as it was checked: kept beside its file as
/// [`RECORD`], and told at `/get/`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Kept {
    file: String,
    arch: String,
    version: String,
    size: u64,
    sha256: String,
}

/// A [`Kept`]'s own record, in its folder.
const RECORD: &str = "kept.json";

/// How getting this version's goes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase", tag = "now")]
enum Now {
    /// What's kept is being looked at, or this version's is about to be had.
    Starting,
    Ready,
    Fetching {
        got: u64,
        of: u64,
    },
    /// Why not, and it's tried again.
    Failed {
        why: String,
    },
    /// This build isn't a release's.
    Unreleased,
}

#[derive(Clone, Debug, Serialize)]
struct Standing {
    client: Client,
    /// The one here: this version's, or the last until it's had.
    kept: Option<Kept>,
    #[serde(flatten)]
    now: Now,
}

/// The apps, and how each stands. Without any turned on, nothing.
#[derive(Clone, Default)]
pub struct Clients(Option<Arc<Inner>>);

struct Inner {
    /// Where they're kept: nowhere without a data folder.
    dir: Option<PathBuf>,
    version: String,
    from: String,
    http: reqwest::Client,
    /// Whose listing is believed; none, whoever's (signature checks off).
    signer: Option<ExpectedSigner>,
    store: Store,
    standing: Mutex<Vec<Standing>>,
    /// Somebody asked for it to be tried again now.
    asked: Notify,
}

impl Clients {
    /// The apps `wanted`, of release `version`, kept in `dir`. What's there
    /// of those turned off goes.
    pub fn new(wanted: Wanted, dir: Option<PathBuf>, version: String, store: Store) -> Self {
        for off in Client::ALL.into_iter().filter(|c| !wanted.clients.contains(c)) {
            if let Some(dir) = dir.as_ref().map(|d| d.join(off.id())).filter(|d| d.is_dir()) {
                tracing::info!(client = off.id(), "the app is turned off: its file here goes");
                discard_folder(&dir);
            }
        }
        if wanted.clients.is_empty() {
            return Clients(None);
        }
        let own = wanted.from.is_some();
        let from = wanted.from.unwrap_or_else(|| RELEASES.into()).replace("{version}", &version);
        // An address the deployment gave may be in the home.
        let http = if own { reqwest::Client::new() } else { crate::oci::public().clone() };
        let signer = (!signing::SignaturePolicy::from_env().is_disabled()).then(|| signer(&version));
        let standing = wanted.clients.iter().map(|&client| Standing { client, kept: None, now: Now::Starting });
        let standing = Mutex::new(standing.collect());
        Clients(Some(Arc::new(Inner { dir, version, from, http, signer, store, standing, asked: Notify::new() })))
    }

    /// The same, believing a listing nobody signed: for tests.
    pub fn unsigned(self) -> Self {
        let inner = self.0.and_then(Arc::into_inner);
        Clients(inner.map(|inner| Arc::new(Inner { signer: None, ..inner })))
    }

    /// Gets what isn't here, then again after a failure or when asked.
    pub async fn run(self) {
        let Some(inner) = self.0 else { return };
        if let Err(why) = to_its_end(inner.recall()).await {
            tracing::error!(%why, "the apps kept here weren't looked at: fetched again");
        }
        let mut again = AGAIN;
        loop {
            if let Err(why) = to_its_end(inner.get_missing()).await {
                inner.fail_all(&why);
            }
            if inner.failing() {
                tokio::select! {
                    () = inner.asked.notified() => again = AGAIN,
                    () = tokio::time::sleep(again) => again = (again * 2).min(AGAIN_MAX),
                }
            } else {
                inner.asked.notified().await;
                again = AGAIN;
            }
        }
    }

    /// A check for each app turned on.
    pub(crate) fn checks(&self) -> Vec<Arc<dyn Check>> {
        let Some(inner) = &self.0 else { return vec![] };
        let of = |s: &Standing| Arc::new(Offered { client: s.client, clients: inner.clone() }) as Arc<dyn Check>;
        inner.standing.locked().iter().map(of).collect()
    }

    fn standing(&self) -> Vec<Standing> {
        self.0.as_ref().map(|inner| inner.standing.locked().clone()).unwrap_or_default()
    }

    /// The app kept for `client`, and where.
    fn kept(&self, client: Client) -> Option<(Kept, PathBuf)> {
        let dir = self.0.as_ref()?.dir.as_ref()?;
        let kept = self.standing().into_iter().find(|s| s.client == client)?.kept?;
        let at = dir.join(client.id()).join(&kept.version).join(&kept.file);
        Some((kept, at))
    }
}

impl Inner {
    fn set(&self, client: Client, change: impl FnOnce(&mut Standing)) {
        if let Some(s) = self.standing.locked().iter_mut().find(|s| s.client == client) {
            change(s);
        }
    }

    fn failing(&self) -> bool {
        self.standing.locked().iter().any(|s| matches!(s.now, Now::Failed { .. }))
    }

    /// Those this version's isn't here for.
    fn missing(&self) -> Vec<Client> {
        self.standing.locked().iter().filter(|s| s.now != Now::Ready).map(|s| s.client).collect()
    }

    fn fail(&self, client: Client, why: &str) {
        tracing::warn!(client = client.id(), version = %self.version, %why, "app not fetched: tried again later");
        self.set(client, |s| s.now = Now::Failed { why: why.to_owned() });
    }

    fn fail_all(&self, why: &str) {
        self.missing().into_iter().for_each(|client| self.fail(client, why));
    }

    /// Finds what's kept from before, each held to its SHA-256.
    async fn recall(&self) {
        let Some(dir) = &self.dir else { return };
        for client in self.missing() {
            let (folder, version) = (dir.join(client.id()), self.version.clone());
            let found = tokio::task::spawn_blocking(move || recalled(&folder, &version)).await;
            let kept = found.unwrap_or_else(|e| {
                tracing::error!(client = client.id(), error = %e, "the app kept here wasn't looked at");
                None
            });
            self.set(client, |s| {
                if kept.as_ref().is_some_and(|k| k.version == self.version) {
                    s.now = Now::Ready;
                }
                s.kept = kept;
            });
        }
    }

    /// Gets this version's of each that isn't here, one at a time.
    async fn get_missing(&self) {
        let missing = self.missing();
        if missing.is_empty() {
            return;
        }
        if !is_release(&self.version) {
            return missing.into_iter().for_each(|client| self.set(client, |s| s.now = Now::Unreleased));
        }
        let Some(dir) = &self.dir else {
            return self.fail_all("there's no data folder to keep it in (PALANTARR_DATA_DIR)");
        };
        missing.iter().for_each(|client| self.set(*client, |s| s.now = Now::Starting));
        let listing = match self.listing().await {
            Ok(listing) => listing,
            Err(why) => return self.fail_all(&why),
        };
        for client in missing {
            let listed = listing.clients.get(client.id());
            let got = match listed {
                Some(listed) => self.get(client, listed, &dir.join(client.id())).await,
                None => Err(format!("release {} has no app for {}", self.version, client.name())),
            };
            match got {
                Ok(kept) => {
                    tracing::info!(client = client.id(), file = %kept.file, size = kept.size, "app fetched, and offered at /get/");
                    self.set(client, |s| (s.kept, s.now) = (Some(kept), Now::Ready));
                    // Now that nothing names them.
                    only_version(&dir.join(client.id()), &self.version);
                }
                Err(why) => self.fail(client, &why),
            }
        }
    }

    /// The release's listing, once it's who should have signed it that did,
    /// and of this version.
    async fn listing(&self) -> Result<Listing, String> {
        let bytes = self.small(LISTING).await?;
        if let Some(signer) = &self.signer {
            let bundle = self.small(SIGNATURE).await?;
            let digest = format!("sha256:{:x}", Sha256::digest(&bytes));
            signing::verify_sigstore_bundle(&bundle, &digest, signer, &signing::trusted_root().await)
                .map_err(|e| format!("the release's listing of its apps isn't signed by palantarr: {e}"))?;
        }
        let listing: Listing = serde_json::from_slice(&bytes)
            .map_err(|e| format!("the release's listing of its apps can't be read: {e}"))?;
        if listing.version != self.version {
            return Err(format!("the apps there are {}'s, and this server is {}", listing.version, self.version));
        }
        Ok(listing)
    }

    /// A small file of the release's.
    async fn small(&self, name: &str) -> Result<Vec<u8>, String> {
        let unread = |why: String| format!("{name} of the release couldn't be fetched: {why}");
        let asked = self.http.get(format!("{}/{name}", self.from)).timeout(LISTING_TIMEOUT).send().await;
        let answer = asked.map_err(|e| unread(crate::body::unanswered(e)))?;
        if !answer.status().is_success() {
            return Err(unread(format!("its source answered {}", answer.status())));
        }
        crate::body::read(answer, crate::body::RELEASE_MAX).await.map_err(unread)
    }

    /// `listed` fetched, checked, and kept in `folder`.
    async fn get(&self, client: Client, listed: &Listed, folder: &Path) -> Result<Kept, String> {
        let Listed { file, arch, size, sha256 } = listed;
        if !is_file_name(file, client.kind().1) {
            return Err(format!("the release lists {file:?}, which isn't an app's file for {}", client.name()));
        }
        if !self.store.disk_leaves(*size) {
            return Err(format!("the server's disk hasn't room for its {} MB", size >> 20));
        }
        let fetching = |got| self.set(client, |s| s.now = Now::Fetching { got, of: *size });
        fetching(0);
        let kept = Kept {
            file: file.clone(),
            arch: arch.clone(),
            version: self.version.clone(),
            size: *size,
            sha256: sha256.to_ascii_lowercase(),
        };
        let folder = folder.join(&self.version);
        // What a server stopped midway left.
        discard_folder(&folder);
        std::fs::create_dir_all(&folder).map_err(|e| unkept(&e))?;
        let part = program_downloads::beside(&folder.join(file));
        let url = format!("{}/{file}", self.from);
        let pin = Pin { url: &url, sha256: &kept.sha256, size: Some(*size) };
        let got = program_downloads::download(&self.http, pin, &part, &fetching).await;
        let put = got.and_then(|_| {
            // Its record last: without it, it isn't kept.
            std::fs::rename(&part, folder.join(file)).map_err(|e| unkept(&e))?;
            let record = serde_json::to_vec(&kept).expect("a record is plain JSON");
            std::fs::write(folder.join(RECORD), record).map_err(|e| unkept(&e))
        });
        if put.is_err() {
            discard(&part);
            discard_folder(&folder);
        }
        put.map(|()| kept)
    }
}

/// An app of palantarr's offered: whether this version's is here.
struct Offered {
    client: Client,
    clients: Arc<Inner>,
}

#[async_trait]
impl Check for Offered {
    fn id(&self) -> String {
        format!("client:{}", self.client.id())
    }
    fn label(&self) -> String {
        format!("The {} app is offered", self.client.name())
    }
    fn severity(&self) -> Severity {
        Severity::Warning
    }
    fn can_fix(&self) -> bool {
        true
    }
    async fn run(&self) -> CheckResult {
        let of = self.clients.standing.locked().iter().find(|s| s.client == self.client).cloned();
        let Some(Standing { kept, now, .. }) = of else { return CheckResult::ok("Turned off") };
        let meanwhile = kept.as_ref().map_or_else(
            || "None is offered at /get/ meanwhile.".to_owned(),
            |k| format!("Version {} is offered at /get/ meanwhile.", k.version),
        );
        let version = &self.clients.version;
        match now {
            Now::Ready => CheckResult::ok(format!("Version {version}, at /get/")),
            Now::Starting => CheckResult::ok(format!("About to be fetched. {meanwhile}")),
            Now::Fetching { got, of } => {
                CheckResult::ok(format!("Fetching version {version}: {} of {} MB. {meanwhile}", got >> 20, of >> 20))
            }
            Now::Failed { why } => CheckResult::failed(format!(
                "Version {version} wasn't fetched: {why}. {meanwhile} It's tried again by itself."
            )),
            Now::Unreleased => CheckResult::failed(format!(
                "This server is a build of its own ({version}), not a release, so there's no app of its version to \
                 fetch: put a file of yours at /get/, or turn this off."
            )),
        }
    }
    async fn fix(&self) -> FixResult {
        self.clients.asked.notify_one();
        FixResult::ok("Trying again: how far it's got is here and at /get/.")
    }
}

// --- What's on disk ---

fn unkept(e: &std::io::Error) -> String {
    format!("it can't be kept on the server: {e}")
}

/// Whether `name` is an app's file of this extension, and no path.
fn is_file_name(name: &str, extension: &str) -> bool {
    let fits = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-');
    name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name.chars().all(fits)
        && name.strip_suffix(extension).is_some_and(|stem| stem.ends_with('.'))
}

/// Whether `version` is a release's (`1.2.0`, `1.2.0-rc.1`), which has apps
/// of its own, and no path either.
fn is_release(version: &str) -> bool {
    let (core, pre) = version.split_once('-').map_or((version, None), |(core, pre)| (core, Some(pre)));
    let numbers: Vec<&str> = core.split('.').collect();
    numbers.len() == 3
        && numbers.iter().all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        && pre.is_none_or(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-'))
}

/// The app kept in `folder`: `version`'s if it's here, else another's. One
/// that isn't what its record says, and any beside it, go.
fn recalled(folder: &Path, version: &str) -> Option<Kept> {
    let mut versions: Vec<String> = versions_in(folder);
    versions.sort_by_key(|v| v != version);
    let kept = versions.iter().find_map(|v| {
        let at = folder.join(v);
        let whole = std::fs::read(at.join(RECORD)).map_err(|e| e.to_string()).and_then(|record| {
            let kept: Kept = serde_json::from_slice(&record).map_err(|e| e.to_string())?;
            let named = kept.version == *v && !kept.file.contains(['/', '\\']);
            let is = program_downloads::sha256_of(&at.join(&kept.file)).map_err(|e| e.to_string())?;
            if named && is == kept.sha256 { Ok(kept) } else { Err("it isn't what was fetched".into()) }
        });
        whole
            .inspect_err(
                |why| tracing::warn!(folder = %at.display(), %why, "an app kept here is dropped: fetched again"),
            )
            .ok()
    });
    only_version(folder, kept.as_ref().map_or("", |k| &k.version));
    kept
}

fn versions_in(folder: &Path) -> Vec<String> {
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!(folder = %folder.display(), error = %e, "the apps kept here can't be listed");
            }
            return vec![];
        }
    };
    entries.filter_map(|e| e.ok()?.file_name().into_string().ok()).collect()
}

/// Removes every version's folder in `folder` but `version`'s.
fn only_version(folder: &Path, version: &str) {
    for other in versions_in(folder).iter().filter(|v| *v != version) {
        discard_folder(&folder.join(other));
    }
}

// --- Routes ---

/// Open without signing in, as `/get/` is: the web app passes its own
/// `/get/clients...` on to these.
pub fn routes() -> Router<AppState> {
    Router::new().route("/api/v1/public/clients", get(list)).route("/api/v1/public/clients/{client}", get(file))
}

#[derive(Serialize)]
struct ClientList {
    clients: Vec<Standing>,
}

/// `GET /api/v1/public/clients`: each app turned on, the one here and how
/// getting this version's goes.
async fn list(State(s): State<AppState>) -> Json<ClientList> {
    Json(ClientList { clients: s.clients.standing() })
}

/// `GET /api/v1/public/clients/{client}`: its file, or the part `Range` asks
/// for. Saved under one name whatever its version, so a launcher's entry
/// finds the new one in the old one's place.
async fn file(State(s): State<AppState>, UrlPath(client): UrlPath<Client>, headers: HeaderMap) -> Response {
    let Some((kept, at)) = s.clients.kept(client) else {
        return error(StatusCode::NOT_FOUND, format!("there's no {} app here", client.name()));
    };
    let (kind, extension) = client.kind();
    let mut answer = crate::file_sets::part_of(&at, &kept.file, kept.size, &headers).await;
    if answer.status().is_success() {
        let to = answer.headers_mut();
        to.insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
        to.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
        to.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        let named = format!("attachment; filename=\"palantarr.{extension}\"");
        to.insert(header::CONTENT_DISPOSITION, HeaderValue::from_str(&named).expect("a plain name"));
    }
    answer.into_response()
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::testing::env;

    use super::*;

    #[test]
    fn none_is_wanted_unless_it_is_turned_on() {
        let read = |vars: &[(&str, String)]| Wanted::from_env(env(vars));
        assert_eq!(read(&[]), Ok(Wanted { clients: vec![], from: None }));
        let on = read(&[
            ("PALANTARR_CLIENT_ANDROID_ENABLED", "true".into()),
            ("PALANTARR_CLIENT_MACOS_ENABLED", "1".into()),
            ("PALANTARR_CLIENT_LINUX_ENABLED", "false".into()),
            ("PALANTARR_CLIENTS_FROM", " https://files.example/v{version}/ ".into()),
        ]);
        let from = Some("https://files.example/v{version}".to_owned());
        assert_eq!(on, Ok(Wanted { clients: vec![Client::Android, Client::Macos], from }));
        assert!(read(&[("PALANTARR_CLIENT_WINDOWS_ENABLED", "ture".into())]).unwrap_err().contains("WINDOWS"));
        for bad in ["files.example", "ftp://files.example", "file:///etc"] {
            assert!(read(&[("PALANTARR_CLIENTS_FROM", bad.into())]).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_a_releases_version_has_apps_and_only_a_file_name_is_one() {
        for yes in ["1.2.0", "0.10.3", "1.2.0-rc.1"] {
            assert!(is_release(yes), "{yes}");
        }
        for no in ["", "local", "main", "local-20270102-030405", "1.2", "1.2.x", "1.2.0-", "1.2.0-../..", "../1.2.0"] {
            assert!(!is_release(no), "{no}");
        }
        assert!(
            is_file_name("palantarr_1.2.0_arm64.apk", "apk") && is_file_name("palantarr-x86_64.AppImage", "AppImage")
        );
        for no in ["../x.apk", "a/b.apk", "a\\b.apk", ".apk", "x.exe", "xapk", "", "a b.apk"] {
            assert!(!is_file_name(no, "apk"), "{no}");
        }
    }

    #[test]
    fn the_listing_is_believed_from_the_workflow_that_writes_it() {
        let workflow = include_str!("../../../.github/workflows/ci.yml");
        for named in [LISTING, SIGNATURE] {
            assert!(workflow.contains(named), "the release workflow doesn't write {named}");
        }
        let signer = signer("1.2.0");
        assert_eq!(signer.source_ref.as_deref(), Some("refs/tags/v1.2.0"));
        assert!(signer.identity.ends_with("/.github/workflows/ci.yml@refs/tags/v1.2.0"));
    }
}
