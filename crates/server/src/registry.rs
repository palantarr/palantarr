//! The plugins the server knows: whoever registered in the last
//! [`EXPIRE_AFTER_SECS`].

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, RwLock},
    time::{Duration, Instant},
};

use std::collections::BTreeMap;

use palantarr_sdk::{
    API_VERSION, EXPIRE_AFTER_SECS, InstallKind, InstallSource, Manifest, Setting, SettingSource, env_name, features,
    needs,
};
use serde::Serialize;

use palantarr_sdk::sync::RwLocked as _;

use crate::data_versions::DataVersions;

#[derive(Clone)]
pub struct Plugin {
    pub url: String,
    pub manifest: Manifest,
    pub last_seen: Instant,
    /// What it shows on the plugin port: issued when it registers, kept
    /// while it keeps registering from the same URL.
    pub key: String,
    /// Where each of its settings comes from, as it last reported.
    pub settings: BTreeMap<String, SettingSource>,
    /// How this plugin was deployed, if known.
    pub install: Option<InstallSource>,
}

/// Printed without its key: whether it has one, as settings and tokens are.
impl std::fmt::Debug for Plugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Plugin")
            .field("url", &self.url)
            .field("manifest", &self.manifest)
            .field("last_seen", &self.last_seen)
            .field("key", &if self.key.is_empty() { "unset" } else { "set" })
            .field("settings", &self.settings)
            .field("install", &self.install)
            .finish()
    }
}

impl Plugin {
    /// A call to this plugin: showing its key, so it knows the server sent
    /// it (a plugin acts only on those), and carrying the trace.
    pub fn call(&self, http: &reqwest::Client, method: reqwest::Method, url: &str) -> reqwest::RequestBuilder {
        palantarr_sdk::telemetry::inject_trace_headers(
            http.request(method, url).header(palantarr_sdk::KEY_HEADER, &self.key),
        )
    }

    /// Whether the server hosts it in-process.
    fn hosted(&self) -> bool {
        self.install.as_ref().is_some_and(|i| i.kind == InstallKind::Wasm)
    }

    /// Whether it's hosted here as taken from the server a device follows.
    pub fn taken(&self) -> bool {
        self.hosted() && self.install.as_ref().is_some_and(|i| i.name.as_deref() == Some("followed"))
    }

    /// Why it can't work yet: the settings it needs ([`needs`]) with no good
    /// value, and how to set them. `None`: it can (or it reports nothing,
    /// and so needs nothing).
    pub fn unconfigured(&self) -> Option<String> {
        let unset =
            |s: &&Setting| matches!(self.settings.get(&s.id), Some(SettingSource::Missing | SettingSource::Invalid));
        let how = |s: &Setting| format!("{} (set {}, or in Settings)", s.label, env_name(&self.manifest.id, &s.id));
        let missing: Vec<String> = needs(&self.manifest.settings)
            .into_iter()
            .filter(|need| need.iter().all(unset))
            .map(|need| need.into_iter().map(how).collect::<Vec<_>>().join(" or "))
            .collect();
        (!missing.is_empty()).then(|| format!("not configured: {}", missing.join("; ")))
    }
}

/// What `GET /api/v1/plugins` shows for one plugin.
#[derive(Serialize)]
pub struct PluginView {
    /// Where it runs: for someone who may manage plugins only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(flatten)]
    pub manifest: Manifest,
    pub last_seen_secs: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub install: Option<InstallSource>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trust: Option<palantarr_sdk::PluginTrustView>,
    /// Why it isn't set up (`Plugin::unconfigured`): absent when it is. A
    /// plugin not set up is never asked for anything.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unconfigured: Option<String>,
    /// Why it's off, and where it's turned on: absent when it's on. One off
    /// adds nothing to the app.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub off: Option<String>,
    /// Whether it's switched on (`PUT /api/v1/plugins/{id}/switch`): for one
    /// that offers no service, and someone who may manage plugins only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub switch: Option<bool>,
    /// The server followed that runs it, by its address, on a device's
    /// server showing its screens: absent for one running here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runs_on: Option<String>,
}

/// How long a plugin the deployment runs has to start, its image pulled and
/// all, before the Doctor says it hasn't.
pub const STARTS_WITHIN: Duration = Duration::from_secs(5 * 60);

#[derive(Clone)]
pub struct Registry {
    /// Shared with whoever looks one up: a lookup copies no manifest.
    plugins: Arc<RwLock<HashMap<String, Arc<Plugin>>>>,
    http: reqwest::Client,
    /// What asks who answers at a URL (its manifest, whether it holds its
    /// key): over a new connection each time, never one kept from before.
    /// A connection is routed once, when it's made: one made while a
    /// rolled pod's address was another plugin's still reaches that one,
    /// and kept, would answer for it at every registration after.
    fresh: reqwest::Client,
    clock: crate::clock::Clock,
    /// Each id's URL, kept after it stops (and across restarts, from the
    /// store): it registers again from there, or once an admin forgets it.
    bound: Arc<RwLock<HashMap<String, String>>>,
    /// Each known id's manifest when it last registered, kept as `bound`
    /// is: what a plugin that isn't registered is missed for.
    known: Arc<RwLock<HashMap<String, Manifest>>>,
    /// Hosted WebAssembly plugins' ids, loopback URL, and management source.
    wasm: Arc<RwLock<HashMap<String, (String, String)>>>,
    /// The ids the deployment runs itself (`PALANTARR_DEPLOYED_PLUGINS`).
    deployed: Arc<RwLock<HashSet<String>>>,
    /// Those of them it starts now: each is to register.
    expected: Arc<RwLock<HashSet<String>>>,
    /// When the server started.
    started: Instant,
    /// The ids palantarr installed, until they're forgotten.
    installed: Arc<RwLock<HashSet<String>>>,
    /// The plugins refused for what they are, as each last tried.
    refused: Arc<RwLock<HashMap<String, Refused>>>,
    /// Which version writes each plugin's data.
    pub(crate) data: Arc<DataVersions>,
}

/// A plugin that can't run on this server, and why: for the Doctor, while
/// it goes on trying.
#[derive(Clone, Debug)]
pub struct Refused {
    pub id: String,
    pub name: String,
    pub why: String,
    /// When it last tried; none for one palantarr runs, which doesn't
    /// again until it's another.
    at: Option<Instant>,
}

#[derive(Debug)]
pub enum RegisterError {
    /// The registration URL is invalid or disallowed by policy.
    RejectedUrl(String),
    /// The URL didn't answer with a manifest.
    Unreachable(String),
    /// It answered with a contract version this server doesn't speak.
    Version(String),
    /// Its manifest has problems (see `Manifest::problems`).
    Invalid(Vec<String>),
    /// It can't do without what this server lacks (`Manifest::requires`), or
    /// a newer version of it has written what it would read
    /// (`Manifest::data_version`).
    CantRun { why: String, lacks: Vec<String> },
    /// Another live plugin is already registered with the same id at a different URL.
    Conflict(String),
    /// The id is live and registering it again didn't present its key.
    KeyRequired(String),
    /// The id was registered from another URL: it registers again from
    /// there, or once an admin forgets it. Which URL is the log's.
    Bound(String),
    /// Its token was derived for another id than its manifest's.
    NotItsToken { token: String, id: String },
}

fn env_allowed_hosts() -> Vec<String> {
    std::env::var("PALANTARR_PLUGIN_ALLOWED_HOSTS")
        .ok()
        .map(|v| v.split([',', '\n']).map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty()).collect())
        .unwrap_or_default()
}

pub use palantarr_sdk::forbidden_ip;

/// Whether `host` resolves only to addresses a registration may name: a name
/// is judged by where it leads, not how it's spelled.
pub async fn resolves_safely(host: &str, port: u16) -> Result<(), String> {
    palantarr_sdk::outbound::resolve(host, port, palantarr_sdk::outbound::Reach::Upstream).await.map(|_| ())
}

impl Default for Registry {
    fn default() -> Self {
        let clock = crate::clock::Clock::default();
        Registry {
            plugins: Default::default(),
            http: plugin_client(true),
            fresh: plugin_client(false),
            started: clock.now(),
            clock,
            bound: Default::default(),
            known: Default::default(),
            wasm: Default::default(),
            deployed: Default::default(),
            expected: Default::default(),
            installed: Default::default(),
            refused: Default::default(),
            data: Default::default(),
        }
    }
}

/// How the server reaches plugins: never following a redirect (a plugin
/// can't send the server, with its key, somewhere else), and every name
/// vetted as it's connected to, not only at registration (DNS rebinding).
/// Not `pooled`, it keeps no connection for another request.
fn plugin_client(pooled: bool) -> reqwest::Client {
    let builder = palantarr_sdk::outbound::builder(palantarr_sdk::outbound::Reach::Upstream)
        .redirect(reqwest::redirect::Policy::none());
    let builder = if pooled { builder } else { builder.pool_max_idle_per_host(0) };
    builder.build().expect("the plugin client builds")
}

/// Validates a plugin registration URL before the server probes it (SSRF guard).
pub fn validate_registration_url(url: &str, allowed_hosts: &[String]) -> Result<(), String> {
    let parsed = reqwest::Url::parse(url).map_err(|e| format!("invalid URL: {e}"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(format!("unsupported scheme {:?}: only http and https are allowed", parsed.scheme()));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("registration URL must not contain credentials".into());
    }
    if parsed.path() != "/" || parsed.query().is_some() || parsed.fragment().is_some() {
        return Err("registration URL is a scheme, host and port: no path, query or fragment".into());
    }
    let Some(raw_host) = parsed.host_str() else {
        return Err("registration URL is missing a host".into());
    };
    if raw_host.is_empty() {
        return Err("registration URL has an empty host".into());
    }
    let ip_candidate = raw_host.strip_prefix('[').and_then(|s| s.strip_suffix(']')).unwrap_or(raw_host);
    if let Ok(ip) = ip_candidate.parse::<std::net::IpAddr>()
        && forbidden_ip(ip)
    {
        return Err(format!("registration host {raw_host} is not allowed"));
    }
    if !allowed_hosts.is_empty() {
        let host_str = raw_host.to_ascii_lowercase();
        let ok = allowed_hosts.iter().any(|rule| {
            if let Some(suffix) = rule.strip_prefix('.') {
                host_str == suffix || host_str.ends_with(rule)
            } else {
                host_str == *rule
            }
        });
        if !ok {
            return Err(format!("registration host {host_str:?} is not in PALANTARR_PLUGIN_ALLOWED_HOSTS"));
        }
    }
    Ok(())
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    /// The time it, and the caches beside it, go by.
    pub fn clock(&self) -> &crate::clock::Clock {
        &self.clock
    }

    /// Keeps `id` for an in-process WebAssembly plugin started at `url`.
    /// Answers where it was reserved before, and by whom.
    pub fn reserve_wasm(&self, id: &str, url: &str, managed_by: &str) -> Option<(String, String)> {
        self.wasm.writing().insert(id.to_owned(), (url.trim_end_matches('/').to_owned(), managed_by.to_owned()))
    }

    /// Where each id registered from before (the store's known plugins).
    pub fn recall(&self, urls: impl IntoIterator<Item = (String, String)>) {
        self.bound.writing().extend(urls);
    }

    /// What each id offered when it last registered (the store's known
    /// plugins).
    pub fn recall_manifests(&self, manifests: impl IntoIterator<Item = (String, Manifest)>) {
        self.known.writing().extend(manifests);
    }

    /// A failure for each known plugin, other than those in `chain`, that
    /// offered `service` (for any of `types`) and isn't registered now: one
    /// that stopped, or isn't back since the server started.
    pub fn missing(&self, chain: &[&str], service: &str, types: &crate::broker::Types) -> Vec<palantarr_sdk::Failure> {
        // Those known first, let go before the live ones are looked at:
        // `record` holds the live ones as it notes what's known.
        let offering: Vec<String> = {
            let known = self.known.reading();
            let offers = |m: &Manifest| crate::broker::offered(m, service, types, None).is_some();
            known
                .iter()
                .filter(|(id, m)| !chain.contains(&id.as_str()) && offers(m))
                .map(|(id, _)| id.clone())
                .collect()
        };
        let mut missing: Vec<palantarr_sdk::Failure> = offering
            .into_iter()
            .filter(|id| self.find(id).is_none())
            .map(|id| palantarr_sdk::Failure::new(id, "not registered: stopped, or not back yet"))
            .collect();
        missing.sort_by(|a, b| a.plugin.cmp(&b.plugin));
        missing
    }

    /// Asks each plugin it recalls, but for those it hosts, to register now
    /// (`POST /v1/registration`) rather than at its next heartbeat. One that
    /// doesn't answer registers when it's back.
    pub async fn ask_to_register(self) {
        let hosted: Vec<String> = self.wasm.reading().values().map(|(url, _)| url.clone()).collect();
        let urls: Vec<String> = self.bound.reading().values().filter(|u| !hosted.contains(u)).cloned().collect();
        let asks = urls.iter().map(|url| {
            self.http.post(format!("{url}/{API_VERSION}/registration")).timeout(Duration::from_secs(5)).send()
        });
        for (url, asked) in urls.iter().zip(futures::future::join_all(asks).await) {
            if let Err(e) = asked {
                tracing::debug!(%url, error = %e, "plugin not asked to register");
            }
        }
    }

    /// How `plugin`'s per-user `collection` travels, as it last declared;
    /// none for a plugin never registered here.
    pub fn user_collection(&self, plugin: &str, collection: &str) -> Option<palantarr_sdk::UserCollection> {
        self.known.reading().get(plugin).map(|m| m.user_collection(collection))
    }

    /// The per-user collections whose documents name files, each with its
    /// plugin, that go to and from the server followed.
    pub fn file_collections(&self) -> Vec<(String, String)> {
        let known = self.known.reading();
        let of = |m: &palantarr_sdk::Manifest| {
            let files = m.user_collections.iter().filter(|c| c.files && c.follows_user());
            files.map(|c| (m.id.clone(), c.collection.clone())).collect::<Vec<_>>()
        };
        known.values().flat_map(of).collect()
    }

    /// Where `id` registered from before, if it did.
    pub fn recalled(&self, id: &str) -> Option<String> {
        self.bound.reading().get(id).cloned()
    }

    /// The plugins the deployment runs itself: its word that each may be on.
    pub fn deployed(&self, ids: impl IntoIterator<Item = String>) {
        self.deployed.writing().extend(ids);
    }

    /// Those of the deployment's plugins it starts beside the server.
    pub fn expecting(&self, ids: impl IntoIterator<Item = String>) {
        self.expected.writing().extend(ids);
    }

    /// The expected plugins that aren't live, by id, once they've had
    /// [`STARTS_WITHIN`] to start.
    pub fn overdue(&self) -> Vec<String> {
        if self.clock.since(self.started) < STARTS_WITHIN {
            return vec![];
        }
        let mut ids: Vec<String> =
            self.expected.reading().iter().filter(|id| self.find(id).is_none()).cloned().collect();
        ids.sort();
        ids
    }

    /// Plugins palantarr installed (the store's, on start).
    pub fn installed(&self, ids: impl IntoIterator<Item = String>) {
        self.installed.writing().extend(ids);
    }

    /// Whether `p` is on, for every service it offers if any, until an admin
    /// says otherwise: hosted here, run by the deployment, or installed by
    /// palantarr. Any other starts off: holding a token for its id is not
    /// an admin's say. Nor is coming from the server a device follows, but
    /// for one that offers no service: that's its own screens alone.
    pub fn admitted(&self, p: &Plugin) -> bool {
        let id = &p.manifest.id;
        p.hosted() && (!p.taken() || p.manifest.offers.is_empty())
            || self.deployed.reading().contains(id)
            || self.installed.reading().contains(id)
    }

    /// Releases a WebAssembly plugin reservation (on uninstall).
    pub fn unreserve_wasm(&self, id: &str) {
        self.wasm.writing().remove(id);
    }

    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    /// `url` without its trailing slash, if a plugin may register from it:
    /// one the server hosts in-process, else an allowed host that doesn't
    /// resolve somewhere it mustn't (SSRF guard). What the URL says is told
    /// back; where its name resolves is not, but [`RegisterError::Unreachable`]
    /// as if nothing answered, so registering maps no names.
    async fn checked_url(&self, url: &str) -> Result<String, RegisterError> {
        let url = url.trim_end_matches('/').to_owned();
        let is_reserved_local = self.wasm.reading().values().any(|(u, _)| u == &url);
        let allowed = if is_reserved_local { Vec::new() } else { env_allowed_hosts() };
        validate_registration_url(&url, &allowed).map_err(|reason| {
            tracing::warn!(%url, %reason, "plugin registration URL rejected");
            RegisterError::RejectedUrl(reason)
        })?;
        if !is_reserved_local
            && let Ok(parsed) = reqwest::Url::parse(&url)
            && let (Some(host), Some(port)) = (parsed.host_str(), parsed.port_or_known_default())
            && let Err(reason) = resolves_safely(host, port).await
        {
            tracing::warn!(%url, %reason, "plugin registration URL rejected");
            return Err(RegisterError::Unreachable(reason));
        }
        Ok(url)
    }

    /// The manifest the plugin at `url` answers with.
    async fn manifest_at(&self, url: &str) -> Result<Manifest, RegisterError> {
        let req = palantarr_sdk::telemetry::inject_trace_headers(
            self.fresh.get(format!("{url}/{API_VERSION}/manifest")).timeout(Duration::from_secs(10)),
        );
        let manifest = req.send().await.and_then(|r| r.error_for_status()).map_err(|e| {
            tracing::warn!(%url, error = %e, "plugin manifest unreachable");
            RegisterError::Unreachable(e.to_string())
        })?;
        crate::body::json(manifest, crate::body::OCI_DOCUMENT_MAX).await.map_err(|e| {
            tracing::warn!(%url, error = %e, "plugin manifest unreadable");
            RegisterError::Unreachable(format!("bad manifest: {e}"))
        })
    }

    /// Asks `url` for its manifest and records it. Returns its key: the one it
    /// had, if it registered from this URL before; a new one otherwise. Refuses
    /// disallowed registration URLs (SSRF guard), a manifest of another id
    /// than `token_for` (the id its token was derived for; None, any), and
    /// overwriting a different live plugin that already holds the same id.
    #[tracing::instrument(skip(self, settings, install), fields(url = %url, plugin = tracing::field::Empty))]
    pub async fn register(
        &self,
        url: &str,
        settings: BTreeMap<String, SettingSource>,
        install: Option<InstallSource>,
        key: Option<&str>,
        token_for: Option<&str>,
    ) -> Result<String, RegisterError> {
        let url = self.checked_url(url).await?;
        let manifest = self.manifest_at(&url).await?;
        tracing::Span::current().record("plugin", manifest.id.as_str());
        self.acceptable(&manifest, &url, token_for).inspect_err(|e| self.note_refused(&manifest, e))?;
        let install = self.deployed_as(&manifest.id, &url, install);
        let p = Plugin { url, manifest, last_seen: self.clock.now(), key: String::new(), settings, install };
        // Live or stopped, it's bound where it was: the plugin token alone
        // mustn't hand its id, and what's kept for it, to another URL.
        held_here(&self.bound.reading(), &p)?;
        self.drop_a_lost_key(&p.manifest.id, &p.url, key).await;
        self.record(p, key)
    }

    /// Why `manifest`'s plugin can't run here, and what of the contract this
    /// server lacks that it can't do without, if that's why.
    pub(crate) fn cant_run(&self, manifest: &Manifest) -> Option<(String, Vec<String>)> {
        let lacks = features::lacking(&manifest.requires, features::known);
        if lacks.is_empty() {
            return self.data.refuses(manifest).map(|why| (why, lacks));
        }
        Some((features::refusal(&format!("{} {}", manifest.name, manifest.version), &lacks), lacks))
    }

    /// Whether `manifest`, at `url`, may register at all: its token's own
    /// (`token_for`, if it showed one), on this server's contract, and sound.
    fn acceptable(&self, manifest: &Manifest, url: &str, token_for: Option<&str>) -> Result<(), RegisterError> {
        if let Some(token) = token_for
            && token != manifest.id
        {
            tracing::warn!(plugin = %manifest.id, %url, token_for = %token, "plugin refused: its token is another id's");
            return Err(RegisterError::NotItsToken { token: token.to_owned(), id: manifest.id.clone() });
        }
        if manifest.api_version != API_VERSION {
            tracing::warn!(plugin = %manifest.id, %url, plugin_api = %manifest.api_version, server_api = API_VERSION, "plugin refused: contract version mismatch");
            return Err(RegisterError::Version(manifest.api_version.clone()));
        }
        // Before its problems: some may be only what this server doesn't know.
        if let Some((why, lacks)) = self.cant_run(manifest) {
            tracing::warn!(plugin = %manifest.id, %url, "plugin refused: {why}");
            return Err(RegisterError::CantRun { why, lacks });
        }
        let problems = manifest.problems();
        if !problems.is_empty() {
            tracing::warn!(plugin = %manifest.id, %url, ?problems, "plugin refused: its manifest has problems");
            return Err(RegisterError::Invalid(problems));
        }
        Ok(())
    }

    /// Keeps why `manifest`'s plugin was refused, if that's for what it is.
    fn note_refused(&self, manifest: &Manifest, e: &RegisterError) {
        let RegisterError::CantRun { why, .. } = e else { return };
        self.refuse(manifest, why, Some(self.clock.now()));
    }

    /// Keeps `why` `manifest`'s plugin can't run, last tried `at`.
    pub(crate) fn refuse(&self, manifest: &Manifest, why: &str, at: Option<Instant>) {
        if !palantarr_sdk::is_id(&manifest.id) {
            return;
        }
        let (id, name) = (manifest.id.clone(), manifest.name.clone());
        let mut refused = self.refused.writing();
        refused.retain(|_, r| r.at.is_none_or(|at| self.recent(at)));
        refused.insert(id.clone(), Refused { id, name, why: why.to_owned(), at });
    }

    /// The plugins refused for what they are, still trying, by id.
    pub fn refused(&self) -> Vec<Refused> {
        let mut refused: Vec<Refused> =
            self.refused.reading().values().filter(|r| r.at.is_none_or(|at| self.recent(at))).cloned().collect();
        refused.sort_by(|a, b| a.id.cmp(&b.id));
        refused
    }

    /// How `id` at `url` was deployed: as `said`, but only the server marks
    /// a plugin hosted in-process; an external plugin can't claim it.
    fn deployed_as(&self, id: &str, url: &str, said: Option<InstallSource>) -> Option<InstallSource> {
        match self.wasm.reading().get(id) {
            Some((at, managed)) if at == url => Some(InstallSource::wasm(managed.clone())),
            _ => said.filter(|i| i.kind != InstallKind::Wasm),
        }
    }

    /// Puts `p` among the live plugins, if its id is free for it, showing
    /// `presented`: its key.
    fn record(&self, mut p: Plugin, presented: Option<&str>) -> Result<String, RegisterError> {
        let id = p.manifest.id.clone();
        let mut plugins = self.plugins.writing();
        let mut bound = self.bound.writing();
        // Again, held with the plugins: the installer may have bound it since.
        held_here(&bound, &p)?;
        let holder = plugins.get(&id).filter(|now| self.live_at(now));
        if let Some(now) = holder {
            gives_way(now, &p)?;
        }
        p.key = key_for(holder, &p, presented)?;
        p.last_seen = self.clock.now();
        bound.insert(id.clone(), p.url.clone());
        drop(bound);
        self.refused.writing().remove(&id);
        self.known.writing().insert(id.clone(), p.manifest.clone());
        let (key, url) = (p.key.clone(), p.url.clone());
        match plugins.insert(id.clone(), Arc::new(p)) {
            None => tracing::info!(plugin = %id, %url, "plugin registered"),
            Some(p) if p.url != url => tracing::warn!(plugin = %id, from = %p.url, to = %url, "plugin moved"),
            Some(_) => tracing::debug!(plugin = %id, %url, "plugin heartbeat"),
        }
        Ok(key)
    }

    /// A key is live once issued, before its answer arrives: lost on the way
    /// (the plugin's timeout, a dropped connection, the store failing after),
    /// the server would call the plugin with a key it never got, and refuse
    /// its registrations for want of it, until it expired. So a registration
    /// from `id`'s live URL without its key asks the plugin there whether it
    /// holds it (`GET /v1/key`): refused (401), the key is dropped, and a new
    /// one issued. Only the plugin at that URL can say so; a plugin that
    /// holds its key keeps it.
    async fn drop_a_lost_key(&self, id: &str, url: &str, presented: Option<&str>) {
        let unheld = self.plugins.reading().get(id).cloned().filter(|p| {
            p.url == url && self.live_at(p) && !presented.is_some_and(|k| crate::secrets::same_secret(k, &p.key))
        });
        let Some(p) = unheld else { return };
        if self.holds_its_key(&p).await != Some(false) {
            return;
        }
        let mut plugins = self.plugins.writing();
        if plugins.get(id).is_some_and(|now| now.key == p.key) {
            plugins.remove(id);
            tracing::warn!(plugin = %id, %url, "plugin doesn't hold the key it was issued: issuing another");
        }
    }

    /// Whether the plugin at `p`'s URL holds `p`'s key, if it answers.
    async fn holds_its_key(&self, p: &Plugin) -> Option<bool> {
        let probe = p.call(&self.fresh, reqwest::Method::GET, &format!("{}/{API_VERSION}/key", p.url));
        let answer = probe.timeout(Duration::from_secs(5)).send().await.ok()?;
        Some(answer.status() != reqwest::StatusCode::UNAUTHORIZED)
    }

    /// The live plugin whose key this is.
    pub fn by_key(&self, key: &str) -> Option<Arc<Plugin>> {
        let plugins = self.plugins.reading();
        plugins.values().find(|p| self.live_at(p) && crate::secrets::same_secret(key, &p.key)).cloned()
    }

    /// The current key issued to `id`, if it is registered.
    pub fn key_of(&self, id: &str) -> Option<String> {
        self.plugins.reading().get(id).map(|p| p.key.clone())
    }

    /// Updates the reported setting sources of an already-registered plugin
    /// (used by the in-process Wasm host when settings change).
    pub fn update_settings_sources(&self, id: &str, settings: BTreeMap<String, SettingSource>) {
        if let Some(p) = self.plugins.writing().get_mut(id) {
            Arc::make_mut(p).settings = settings;
        }
    }

    /// Whether `p` registered in the last [`EXPIRE_AFTER_SECS`].
    fn live_at(&self, p: &Plugin) -> bool {
        self.recent(p.last_seen)
    }

    fn recent(&self, at: Instant) -> bool {
        self.clock.since(at) < Duration::from_secs(EXPIRE_AFTER_SECS)
    }

    /// The live plugins, by id.
    pub fn live(&self) -> Vec<Arc<Plugin>> {
        let mut live: Vec<Arc<Plugin>> = self.plugins.reading().values().filter(|p| self.live_at(p)).cloned().collect();
        live.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
        live
    }

    /// Live plugin `id`.
    pub fn find(&self, id: &str) -> Option<Arc<Plugin>> {
        self.plugins.reading().get(id).filter(|p| self.live_at(p)).cloned()
    }

    /// Binds `id` to `url` before it first registers, here and in the
    /// store, as installed by palantarr: only a plugin at `url` may then
    /// take it (a pod the installer made), and it starts on. One live
    /// elsewhere loses it now, before the install records the trust and
    /// approvals it earned: they reach only the plugin at `url`.
    pub async fn bind(&self, store: &palantarr_store::Store, id: &str, url: &str) -> palantarr_store::Result<()> {
        let url = url.trim_end_matches('/');
        store.bind_plugin(id, url).await?;
        self.recall([(id.to_owned(), url.to_owned())]);
        self.installed([id.to_owned()]);
        let mut plugins = self.plugins.writing();
        if let Some(elsewhere) = plugins.get(id).filter(|p| p.url != url).map(|p| p.url.clone()) {
            plugins.remove(id);
            tracing::warn!(plugin = %id, %elsewhere, bound = %url, "plugin dropped: its id is installed elsewhere");
        }
        Ok(())
    }

    /// When `p` last registered, on the wall's clock.
    pub(crate) fn seen_at(&self, p: &Plugin) -> chrono::DateTime<chrono::Utc> {
        chrono::Utc::now() - self.clock().since(p.last_seen)
    }

    /// Whether `p` still runs as it did: it hasn't said it stopped, nor
    /// started again (it's issued another key), and answers.
    pub(crate) async fn still_runs(&self, p: &Plugin) -> bool {
        self.find(&p.manifest.id).is_some_and(|now| now.key == p.key) && self.holds_its_key(p).await == Some(true)
    }

    /// Whether `id` still runs: heard from lately.
    pub fn running(&self, id: &str) -> bool {
        // Heartbeats arrive every 30s; past 65s it is considered not heard from.
        const QUIET_SECS: u64 = 65;
        self.find(id).is_some_and(|p| self.clock().since(p.last_seen).as_secs() <= QUIET_SECS)
    }

    /// Forgets a stopped plugin everywhere: here, its id's binding to its
    /// URL (so it may register from another), and what the store knows of
    /// it. Whether the store knew it.
    pub async fn forget_known(&self, store: &palantarr_store::Store, id: &str) -> palantarr_store::Result<bool> {
        self.forget(id);
        crate::switches::forget(store, id).await?;
        store.forget_plugin(id).await
    }

    /// Drops a plugin at once (a built-in turned off).
    pub fn forget(&self, id: &str) {
        self.bound.writing().remove(id);
        self.known.writing().remove(id);
        self.installed.writing().remove(id);
        self.refused.writing().remove(id);
        self.data.forget(id);
        if self.plugins.writing().remove(id).is_some() {
            tracing::info!(plugin = %id, "plugin forgotten");
        }
    }

    /// A plugin that said it stopped: not live from now, as if it had gone
    /// quiet, so its next instance registers at once. Its binding and what's
    /// known of it stay.
    pub fn stopped(&self, id: &str) {
        if self.plugins.writing().remove(id).is_some() {
            tracing::info!(plugin = %id, "plugin stopped");
        }
    }

    /// Drops plugins that stopped registering.
    pub fn expire(&self) {
        self.plugins.writing().retain(|id, p| {
            let keep = self.live_at(p);
            if !keep {
                tracing::info!(plugin = %id, "plugin not heard from: taken as gone until it registers again");
            }
            keep
        });
    }
}

/// Whether `p` may have its id where it is: it's hosted here, or its id is
/// bound nowhere, or there.
fn held_here(bound: &HashMap<String, String>, p: &Plugin) -> Result<(), RegisterError> {
    let id = &p.manifest.id;
    match bound.get(id) {
        Some(at) if *at != p.url && !p.hosted() => {
            tracing::warn!(plugin = %id, bound = %at, attempted_url = %p.url, "plugin refused: its id is bound to another URL");
            Err(RegisterError::Bound(id.clone()))
        }
        _ => Ok(()),
    }
}

/// Whether `holder`, live with `p`'s id, lets `p` have it: it's at the same
/// URL, or both are the server's own host's, which puts one version in the
/// place of another.
fn gives_way(holder: &Plugin, p: &Plugin) -> Result<(), RegisterError> {
    if holder.url == p.url || (holder.hosted() && p.hosted()) {
        return Ok(());
    }
    tracing::warn!(
        plugin = %p.manifest.id,
        existing_url = %holder.url,
        attempted_url = %p.url,
        "plugin refused: another live instance already holds this id"
    );
    Err(RegisterError::Conflict(p.manifest.id.clone()))
}

/// `p`'s key: a new one, unless one is live with its id (`holder`). That
/// one keeps its key, and only it can register its id again: the shared
/// plugin token alone would hand the key, and with it the plugin's secrets
/// and storage, to anyone holding it.
fn key_for(holder: Option<&Arc<Plugin>>, p: &Plugin, presented: Option<&str>) -> Result<String, RegisterError> {
    let Some(holder) = holder else { return Ok(crate::grants::token()) };
    if presented.is_some_and(|k| crate::secrets::same_secret(k, &holder.key)) {
        return Ok(holder.key.clone());
    }
    tracing::warn!(plugin = %p.manifest.id, url = %p.url, "plugin refused: its id is live, and its key wasn't presented");
    Err(RegisterError::KeyRequired(p.manifest.id.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plugin_prints_without_its_key() {
        let p = Plugin {
            url: "http://films.example:8080".into(),
            manifest: Manifest { id: "films".into(), ..Default::default() },
            last_seen: Instant::now(),
            key: "the-plugins-own-key".into(),
            settings: BTreeMap::new(),
            install: None,
        };
        let printed = format!("{p:?}");
        assert!(!printed.contains("the-plugins-own-key"), "{printed}");
        assert!(printed.contains("films"), "the rest is there: {printed}");
    }

    /// Each took its two locks in the other's order: every request then
    /// waited, until the server was killed.
    #[test]
    fn a_plugin_registers_while_who_is_missing_is_asked() {
        let offers = serde_json::json!([{ "capability": "library", "media_types": ["film"] }]);
        let manifest = serde_json::json!({ "id": "films", "name": "Films", "version": "0", "api_version": API_VERSION,
                                           "media_types": [], "offers": offers });
        let films = Plugin {
            url: "http://films.example:8080".into(),
            manifest: serde_json::from_value(manifest).unwrap(),
            last_seen: Instant::now(),
            key: String::new(),
            settings: BTreeMap::new(),
            install: None,
        };
        let registry = Registry::new();
        let key = registry.record(films.clone(), None).unwrap();
        let (done, finished) = std::sync::mpsc::channel();
        let (registering, asking, asked) = (registry.clone(), registry, done.clone());
        std::thread::spawn(move || {
            for _ in 0..50_000 {
                registering.record(films.clone(), Some(&key)).unwrap();
            }
            done.send(()).unwrap();
        });
        std::thread::spawn(move || {
            for _ in 0..50_000 {
                assert!(asking.missing(&[], "library", &crate::broker::Types::of(None)).is_empty());
            }
            asked.send(()).unwrap();
        });
        for _ in 0..2 {
            finished.recv_timeout(palantarr_sdk::testing::COMES_IN).expect("both go on");
        }
    }

    #[tokio::test]
    async fn the_server_follows_no_plugin_redirect() {
        let app = axum::Router::new()
            .route("/", axum::routing::get(|| async { axum::response::Redirect::temporary("/elsewhere") }))
            .route("/elsewhere", axum::routing::get(|| async { "followed" }));
        let addr = palantarr_sdk::testing::serve(app).await;
        let registry = Registry::new();
        let r = registry.http.get(format!("{}/", addr.replace("127.0.0.1", "localhost"))).send().await.unwrap();
        assert!(r.status().is_redirection(), "{}", r.status());
    }

    #[tokio::test]
    async fn a_lookup_shares_the_plugin_instead_of_copying_it() {
        let manifest = serde_json::json!({"id": "shared", "name": "Shared", "version": "0", "api_version": API_VERSION,
                                          "media_types": []});
        let app = axum::Router::new()
            .route("/v1/manifest", axum::routing::get(move || std::future::ready(axum::Json(manifest.clone()))));
        let addr = palantarr_sdk::testing::serve(app).await;
        let registry = Registry::new();
        let key = registry.register(&addr, BTreeMap::new(), None, None, None).await.unwrap();

        let found = registry.find("shared").unwrap();
        assert!(Arc::ptr_eq(&found, &registry.by_key(&key).unwrap()));
        assert!(Arc::ptr_eq(&found, &registry.live()[0]));
    }

    #[test]
    fn registration_url_validation_blocks_ssrf_and_enforces_allowlist() {
        assert!(validate_registration_url("http://127.0.0.1:8080", &[]).is_ok());
        assert!(validate_registration_url("http://palantarr-plugin-films.media.svc:8080", &[]).is_ok());
        assert!(validate_registration_url("file:///etc/passwd", &[]).is_err());
        assert!(validate_registration_url("http://user:pass@plugin:8080", &[]).is_err());
        assert!(validate_registration_url("http://169.254.169.254/latest/meta-data", &[]).is_err());
        assert!(validate_registration_url("http://[fe80::1]:8080", &[]).is_err());
        assert!(validate_registration_url("http://0.0.0.0:8080", &[]).is_err());

        let allow = vec![".media.svc".to_owned(), "localhost".to_owned()];
        assert!(validate_registration_url("http://films.media.svc:8080", &allow).is_ok());
        assert!(validate_registration_url("http://localhost:9000", &allow).is_ok());
        assert!(validate_registration_url("http://evil.example:8080", &allow).is_err());
    }

    #[test]
    fn a_registration_url_is_where_a_plugin_is_served_and_nothing_more() {
        // A path or a query would have the server ask anything on a host it
        // reaches, its key and a user's grant in hand.
        for bad in ["http://plugin:8080/admin", "http://plugin:8080/?x=1", "http://plugin:8080#f", "http://plugin/a/"] {
            let refused = validate_registration_url(bad, &[]).unwrap_err();
            assert!(refused.contains("path"), "{bad}: {refused}");
        }
        assert!(validate_registration_url("http://plugin:8080/", &[]).is_ok());
        assert!(validate_registration_url("https://plugin", &[]).is_ok());
    }

    #[test]
    fn link_local_is_refused_however_its_address_is_written() {
        for bad in ["http://[::ffff:169.254.169.254]/", "http://[::ffff:0.0.0.0]:8080", "http://[::]:8080"] {
            assert!(validate_registration_url(bad, &[]).is_err(), "{bad}");
        }
        assert!(forbidden_ip("169.254.169.254".parse().unwrap()));
        assert!(forbidden_ip("::ffff:169.254.169.254".parse().unwrap()));
        assert!(!forbidden_ip("10.0.0.5".parse().unwrap()));
    }

    #[tokio::test]
    async fn a_name_is_judged_by_what_it_resolves_to() {
        // localhost resolves to loopback: allowed (built-ins live there).
        assert!(resolves_safely("localhost", 8080).await.is_ok());
        assert!(resolves_safely("169.254.169.254", 80).await.is_err());
    }
}
