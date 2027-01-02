//! The server's health checks, for the Doctor (`palantarr-doctor`).
//!
//! The checks follow the live plugins, so the Doctor is built per request from
//! the registry and the store: two for storage (it answers; it outlives a
//! restart), one that anything is registered at all, and one per
//! plugin that it still answers its manifest in a contract this server speaks.
//! It answers a line at a time ([`streamed`]), so a slow check holds back
//! only itself.

use std::{
    collections::HashMap,
    convert::Infallible,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use async_trait::async_trait;
use axum::{
    body::Body,
    http::{HeaderName, header},
    response::{IntoResponse as _, Response},
};
use futures::StreamExt as _;
use palantarr_doctor::{Check, CheckResult, Doctor, FixResult, Line, Severity};
use palantarr_sdk::{API_VERSION, CheckOutcome, Manifest};

use palantarr_store::{Store, known_plugins::KnownPlugin};

use crate::{
    registry::{Plugin, Registry},
    users::Users,
};
use palantarr_sdk::sync::Locked as _;

/// The deployment's default plugins: any not installed yet, and why.
struct DefaultPlugins {
    record: Result<crate::defaults::Record, String>,
}

#[async_trait]
impl Check for DefaultPlugins {
    fn id(&self) -> String {
        "default-plugins".into()
    }
    fn label(&self) -> String {
        "Default plugins".into()
    }
    fn severity(&self) -> Severity {
        Severity::Warning
    }
    async fn run(&self) -> CheckResult {
        let record = match &self.record {
            Ok(record) => record,
            Err(e) => return CheckResult::failed(format!("The record of what's been installed can't be read: {e}")),
        };
        if record.pending.is_empty() {
            return CheckResult::ok(format!("{} installed", record.installed.len()));
        }
        let why: Vec<String> = record.pending.iter().map(|(id, why)| format!("{id} ({why})")).collect();
        CheckResult::failed(format!("Not installed yet, tried again every minute: {}", why.join("; ")))
    }
}

/// Fields declared two ways within a media type.
struct FieldsAgree {
    conflicts: Vec<palantarr_sdk::FieldConflict>,
}

#[async_trait]
impl Check for FieldsAgree {
    fn id(&self) -> String {
        "fields-agree".into()
    }
    fn label(&self) -> String {
        "Plugins' fields agree".into()
    }
    fn severity(&self) -> Severity {
        Severity::Warning
    }
    async fn run(&self) -> CheckResult {
        if self.conflicts.is_empty() {
            return CheckResult::ok("Each field is declared one way within its media type");
        }
        let each: Vec<String> = self.conflicts.iter().map(ToString::to_string).collect();
        CheckResult::failed(format!(
            "Declared two ways, so the first plugin by id's is shown: {}. Update the plugins.",
            each.join("; ")
        ))
    }
}

struct AnyPlugins {
    count: usize,
}

#[async_trait]
impl Check for AnyPlugins {
    fn id(&self) -> String {
        "plugins".into()
    }
    fn label(&self) -> String {
        "Plugins registered".into()
    }
    async fn run(&self) -> CheckResult {
        match self.count {
            0 => CheckResult::failed(
                "No plugins have registered: nothing to show. Install one (see Plugins in the docs).",
            ),
            1 => CheckResult::ok("1 plugin"),
            n => CheckResult::ok(format!("{n} plugins")),
        }
    }
}

struct PluginAnswers {
    plugin: Arc<Plugin>,
    http: reqwest::Client,
    addresses: Addresses,
}

#[async_trait]
impl Check for PluginAnswers {
    fn id(&self) -> String {
        format!("plugin:{}", self.plugin.manifest.id)
    }
    fn label(&self) -> String {
        format!("{} plugin", self.plugin.manifest.name)
    }
    fn severity(&self) -> Severity {
        Severity::Warning
    }
    async fn run(&self) -> CheckResult {
        let url = format!("{}/{API_VERSION}/manifest", self.plugin.url);
        let req = self.plugin.call(&self.http, reqwest::Method::GET, &url).timeout(Duration::from_secs(5));
        let answer = req.send().await.and_then(|r| r.error_for_status());
        match answer {
            Err(e) => CheckResult::failed(format!(
                "Not answering{}: {}",
                self.addresses.at(&self.plugin.url),
                crate::body::unanswered(e)
            )),
            Ok(r) => match crate::body::json::<Manifest>(r, crate::body::PLUGIN_ANSWER_MAX).await {
                Err(e) => CheckResult::failed(format!("Answered, but not with a manifest: {e}")),
                Ok(m) if m.api_version != API_VERSION => CheckResult::failed(format!(
                    "Speaks contract {}, this server {API_VERSION}: upgrade one of them",
                    m.api_version
                )),
                Ok(m) => CheckResult::ok(format!("v{}{}", m.version, self.addresses.at(&self.plugin.url))),
            },
        }
    }
}

/// The store answers. Critical: settings can't be read or kept without it.
struct StoreAnswers {
    store: Store,
}

#[async_trait]
impl Check for StoreAnswers {
    fn id(&self) -> String {
        "storage".into()
    }
    fn label(&self) -> String {
        "Storage".into()
    }
    fn severity(&self) -> Severity {
        Severity::Critical
    }
    async fn run(&self) -> CheckResult {
        match (self.store.ping().await, self.store.path()) {
            (Err(e), _) => CheckResult::failed(format!("The database isn't answering: {e}")),
            (Ok(()), Some(path)) => CheckResult::ok(format!("SQLite at {}", path.display())),
            (Ok(()), None) => CheckResult::ok("In memory"),
        }
    }
}

/// What's stored is kept: a warning when the server has no data directory,
/// so settings go when it restarts.
struct StoreKept {
    store: Store,
}

#[async_trait]
impl Check for StoreKept {
    fn id(&self) -> String {
        "storage:kept".into()
    }
    fn label(&self) -> String {
        "Settings kept across restarts".into()
    }
    fn severity(&self) -> Severity {
        Severity::Warning
    }
    async fn run(&self) -> CheckResult {
        match self.store.path() {
            Some(_) => CheckResult::ok("On disk"),
            None => CheckResult::failed("No data directory: set PALANTARR_DATA_DIR, or settings are lost on restart"),
        }
    }
}

/// A plugin's required settings have values.
struct PluginConfigured {
    plugin: Arc<Plugin>,
}

#[async_trait]
impl Check for PluginConfigured {
    fn id(&self) -> String {
        format!("plugin-config:{}", self.plugin.manifest.id)
    }
    fn label(&self) -> String {
        format!("{} settings", self.plugin.manifest.name)
    }
    fn severity(&self) -> Severity {
        Severity::Warning
    }
    async fn run(&self) -> CheckResult {
        match self.plugin.unconfigured() {
            Some(why) => CheckResult::failed(why),
            None => CheckResult::ok("Configured"),
        }
    }
}

/// A plugin that's off and waits for an admin to say whether it's on.
struct Waiting {
    plugin: Arc<Plugin>,
    why: String,
}

#[async_trait]
impl Check for Waiting {
    fn id(&self) -> String {
        format!("plugin-off:{}", self.plugin.manifest.id)
    }
    fn label(&self) -> String {
        format!("{} is on", self.plugin.manifest.name)
    }
    fn severity(&self) -> Severity {
        Severity::Warning
    }
    async fn run(&self) -> CheckResult {
        CheckResult::failed(self.why.clone())
    }
}

/// A check for each plugin that waits to be turned on.
async fn waiting(s: &crate::api::AppState) -> impl Iterator<Item = Arc<dyn Check>> {
    crate::switches::all(s).await.into_iter().filter_map(|on| {
        let off = on.off.filter(|off| off.waiting)?;
        Some(Arc::new(Waiting { plugin: on.plugin, why: off.why }) as Arc<dyn Check>)
    })
}

/// Who the admins are, and how they got to be: so a wrong first-user claim
/// (whoever reached a fresh instance first) is noticed.
struct Admins {
    store: Store,
    users: Users,
}

#[async_trait]
impl Check for Admins {
    fn id(&self) -> String {
        "admins".into()
    }
    fn label(&self) -> String {
        "Admins".into()
    }
    fn severity(&self) -> Severity {
        Severity::Warning
    }
    async fn run(&self) -> CheckResult {
        let mut named: Vec<&String> = self.users.named_admins().collect();
        if !named.is_empty() {
            named.sort();
            return CheckResult::ok(format!(
                "From PALANTARR_ADMINS: {}",
                named.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
            ));
        }
        match self.store.users().await {
            Err(e) => CheckResult::failed(format!("Users can't be read: {e}")),
            Ok(users) => {
                let admins: Vec<String> = users
                    .iter()
                    .filter(|u| u.group == "admin")
                    .map(|u| if u.how == "first" { format!("{} (the first to sign in)", u.id) } else { u.id.clone() })
                    .collect();
                if admins.is_empty() {
                    CheckResult::ok("None named: without a login, everyone is admin")
                } else {
                    CheckResult::ok(admins.join(", "))
                }
            }
        }
    }
}

/// Whether the UI's API needs a login, and where the deployment says it
/// publishes it: with none, whoever reaches it is palantarr's one user.
#[derive(Clone, Debug, Default)]
pub struct Login {
    pub require_auth: bool,
    pub published_on: Vec<String>,
}

impl Login {
    /// Where it's published beyond this machine.
    fn beyond(&self) -> Vec<&str> {
        self.published_on.iter().map(String::as_str).filter(|on| !crate::hosts::loopback(on)).collect()
    }
}

#[async_trait]
impl Check for Login {
    fn id(&self) -> String {
        "login".into()
    }
    fn label(&self) -> String {
        "Sign-in".into()
    }
    fn severity(&self) -> Severity {
        Severity::Warning
    }
    async fn run(&self) -> CheckResult {
        if self.require_auth {
            CheckResult::ok("Required: users come from the login proxy")
        } else if self.beyond().is_empty() {
            CheckResult::ok("Off: everyone on this machine is the one default user")
        } else {
            CheckResult::failed(format!(
                "Off, though published on {}: whoever reaches it is the one default user. \
                 Put the login in front, or publish on 127.0.0.1",
                self.beyond().join(", ")
            ))
        }
    }
}

/// A plugin that registered once and has stopped: it fails until it's back,
/// or an admin forgets it.
struct Quiet {
    plugin: KnownPlugin,
    store: Store,
    registry: Registry,
    addresses: Addresses,
}

#[async_trait]
impl Check for Quiet {
    fn id(&self) -> String {
        format!("plugin:{}", self.plugin.id)
    }
    fn label(&self) -> String {
        format!("{} plugin", self.plugin.name)
    }
    fn severity(&self) -> Severity {
        Severity::Warning
    }
    fn can_fix(&self) -> bool {
        true
    }
    async fn run(&self) -> CheckResult {
        // Still known? (After the fix, it isn't: that's the fix verified.)
        match self.store.known_plugins().await {
            Ok(known) if !known.iter().any(|k| k.id == self.plugin.id) => CheckResult::ok("Forgotten"),
            Err(e) => CheckResult::failed(format!("The store can't say: {e}")),
            Ok(_) => CheckResult::failed(format!(
                "Not heard from since {}{}. Gone for good? Forget it.",
                self.plugin.last_seen.format("%Y-%m-%d %H:%M UTC"),
                self.addresses.at(&self.plugin.url)
            )),
        }
    }
    async fn fix(&self) -> FixResult {
        match self.registry.forget_known(&self.store, &self.plugin.id).await {
            Ok(_) => FixResult::ok(format!("Forgot {}", self.plugin.name)),
            Err(e) => FixResult::failed(format!("Not forgotten: {e}")),
        }
    }
}

/// The checks of the deployment's plugins that haven't come since the server
/// started: not those the store knows (if quiet, [`Quiet`]'s), nor those that
/// can't run here ([`CantRun`]'s).
fn missing(registry: &Registry, known: &[KnownPlugin]) -> Vec<Arc<dyn Check>> {
    let on_kubernetes = std::env::var_os("KUBERNETES_SERVICE_HOST").is_some();
    let refused = registry.refused();
    let told = |id: &str| known.iter().any(|k| k.id == id) || refused.iter().any(|r| r.id == id);
    let missing = registry.overdue().into_iter().filter(|id| !told(id));
    missing.map(|id| Arc::new(Missing { id, on_kubernetes }) as Arc<dyn Check>).collect()
}

/// A plugin the deployment runs that has never registered.
struct Missing {
    id: String,
    on_kubernetes: bool,
}

#[async_trait]
impl Check for Missing {
    fn id(&self) -> String {
        format!("plugin-missing:{}", self.id)
    }
    fn label(&self) -> String {
        format!("{} has started", self.id)
    }
    fn severity(&self) -> Severity {
        Severity::Warning
    }
    async fn run(&self) -> CheckResult {
        let why = if self.on_kubernetes {
            "Its pod's events or log say why: find it with `kubectl get pods -A -l app.kubernetes.io/component=plugin`, \
             then `kubectl describe pod` and `kubectl logs` with its name and namespace."
        } else {
            "Its container's log says why, or that it isn't running."
        };
        CheckResult::failed(format!(
            "The deployment runs it, and palantarr hasn't heard from it: it hasn't started, or can't reach the server. {why}"
        ))
    }
}

/// A plugin that tries to register and can't run on this server.
struct CantRun(crate::registry::Refused);

#[async_trait]
impl Check for CantRun {
    fn id(&self) -> String {
        format!("plugin-refused:{}", self.0.id)
    }
    fn label(&self) -> String {
        format!("{} can run here", self.0.name)
    }
    fn severity(&self) -> Severity {
        Severity::Warning
    }
    async fn run(&self) -> CheckResult {
        CheckResult::failed(self.0.why.clone())
    }
}

/// A plugin whose stored data is still of an earlier version.
struct DataBehind {
    kept: palantarr_store::data_versions::DataVersion,
    /// Whether the plugin runs.
    running: bool,
}

#[async_trait]
impl Check for DataBehind {
    fn id(&self) -> String {
        format!("plugin-data:{}", self.kept.plugin)
    }
    fn label(&self) -> String {
        format!("{}'s stored data is brought forward", self.kept.plugin)
    }
    fn severity(&self) -> Severity {
        Severity::Warning
    }
    async fn run(&self) -> CheckResult {
        let (from, to) = (self.kept.from_version.unwrap_or_default(), self.kept.version);
        CheckResult::failed(match &self.kept.problem {
            Some(why) => format!("from version {from} to {to}: {why}"),
            None if self.running => format!("from version {from} to {to}: under way"),
            None => format!("from version {from} to {to}: waiting for {} to start", self.kept.plugin),
        })
    }
}

/// How long a plugin's own check's answer is kept.
pub const PLUGIN_CHECK_TTL: Duration = Duration::from_secs(60);

/// What plugins' own checks last answered. Each asks the plugin, which
/// often asks its upstream, and every open tab polls the Doctor: they share
/// an answer for [`PLUGIN_CHECK_TTL`], or until the plugin changes.
#[derive(Clone)]
pub struct PluginChecks {
    clock: crate::clock::Clock,
    answers: Arc<Mutex<HashMap<String, Answer>>>,
}

/// A check's answer, from the plugin at that URL and version.
struct Answer {
    plugin: String,
    url: String,
    version: String,
    at: Instant,
    result: CheckResult,
}

impl PluginChecks {
    pub fn new(clock: crate::clock::Clock) -> Self {
        PluginChecks { clock, answers: Default::default() }
    }

    /// Forgets `plugin`'s answers.
    pub fn forget(&self, plugin: &str) {
        self.answers.locked().retain(|_, a| a.plugin != plugin);
    }

    pub fn clear(&self) {
        self.answers.locked().clear();
    }

    fn get(&self, id: &str, p: &Plugin) -> Option<CheckResult> {
        let answers = self.answers.locked();
        let a = answers.get(id)?;
        (a.url == p.url && a.version == p.manifest.version && self.clock.since(a.at) < PLUGIN_CHECK_TTL)
            .then(|| a.result.clone())
    }

    fn put(&self, id: String, p: &Plugin, result: CheckResult) {
        let answer = Answer {
            plugin: p.manifest.id.clone(),
            url: p.url.clone(),
            version: p.manifest.version.clone(),
            at: self.clock.now(),
            result,
        };
        self.answers.locked().insert(id, answer);
    }
}

/// A check a plugin declares, run by asking it.
struct Declared {
    plugin: Arc<Plugin>,
    check: String,
    label: String,
    http: reqwest::Client,
    answers: PluginChecks,
}

#[async_trait]
impl Check for Declared {
    fn id(&self) -> String {
        format!("plugin-check:{}:{}", self.plugin.manifest.id, self.check)
    }
    fn label(&self) -> String {
        format!("{}: {}", self.plugin.manifest.name, self.label)
    }
    // A plugin's own checks are never critical.
    fn severity(&self) -> Severity {
        Severity::Warning
    }
    async fn run(&self) -> CheckResult {
        let id = self.id();
        if let Some(kept) = self.answers.get(&id, &self.plugin) {
            return kept;
        }
        let result = self.ask(&[]).await;
        self.answers.put(id, &self.plugin, result.clone());
        result
    }
}

impl Declared {
    /// Asks it, of an item's `types`, if of one.
    async fn ask(&self, types: &[&str]) -> CheckResult {
        let url = format!("{}/{API_VERSION}/checks/{}", self.plugin.url, self.check);
        let req = self.plugin.call(&self.http, reqwest::Method::GET, &url).timeout(Duration::from_secs(5));
        let req = if types.is_empty() { req } else { req.query(&[("types", types.join(","))]) };
        let answer = req.send().await.and_then(|r| r.error_for_status());
        match answer {
            Err(e) => CheckResult::failed(format!("Didn't answer: {}", crate::body::unanswered(e))),
            Ok(r) => match crate::body::json::<CheckOutcome>(r, crate::body::PLUGIN_ANSWER_MAX).await {
                Ok(o) if o.ok => CheckResult::ok(o.message),
                Ok(o) => CheckResult::failed(o.message),
                Err(e) => CheckResult::failed(format!("Answered, but not with a check's outcome: {e}")),
            },
        }
    }
}

/// What `plugin`'s own check `check` answers, kept as the Doctor keeps it
/// (for [`PLUGIN_CHECK_TTL`]): a viewer's availability. Of an item's
/// `types` it's asked each time, as one's opened.
pub async fn plugin_check(s: &crate::api::AppState, plugin: Arc<Plugin>, check: &str, types: &[&str]) -> CheckResult {
    let declared = Declared {
        plugin,
        check: check.to_owned(),
        label: String::new(),
        http: s.registry.http().clone(),
        answers: s.plugin_checks.clone(),
    };
    if types.is_empty() { declared.run().await } else { declared.ask(types).await }
}

/// The keys a plugin's checks are registered under: `plugin:<id>`,
/// `plugin-config:<id>` (when it has settings) and `plugin-check:<id>:<check>`.
pub fn check_keys(m: &Manifest) -> Vec<(String, String)> {
    let mut keys = vec![(format!("plugin:{}", m.id), format!("{} plugin", m.name))];
    if !m.settings.is_empty() {
        keys.push((format!("plugin-config:{}", m.id), format!("{} settings", m.name)));
    }
    keys.extend(m.checks.iter().map(|c| (format!("plugin-check:{}:{}", m.id, c.id), c.label.clone())));
    keys
}

/// Reports whether a plugin installer (in-process Wasm or opt-in Kubernetes
/// pod installer) is on, how many plugins it manages, and any errors.
struct PluginHostCheck {
    installer: Arc<dyn crate::installer::Installer>,
}

#[async_trait]
impl Check for PluginHostCheck {
    fn id(&self) -> String {
        "plugin-host".into()
    }
    fn label(&self) -> String {
        "Plugin host".into()
    }
    fn severity(&self) -> Severity {
        Severity::Warning
    }
    async fn run(&self) -> CheckResult {
        match self.installer.health().await {
            Ok(said) => CheckResult::ok(said),
            Err(why) => CheckResult::failed(why),
        }
    }
}

/// Warns when signature verification is explicitly disabled via environment.
struct SignaturePolicyCheck;

#[async_trait]
impl Check for SignaturePolicyCheck {
    fn id(&self) -> String {
        "signature-verification".into()
    }
    fn label(&self) -> String {
        "Plugin signature verification".into()
    }
    fn severity(&self) -> Severity {
        Severity::Warning
    }
    async fn run(&self) -> CheckResult {
        match crate::signing::SignaturePolicy::from_env() {
            crate::signing::SignaturePolicy::Disabled => CheckResult::failed(
                "Disabled (PALANTARR_VERIFY_SIGNATURES=false): OCI plugin signatures are not checked",
            ),
            crate::signing::SignaturePolicy::Strict => CheckResult::ok("Strict (cosign verification enforced)"),
            crate::signing::SignaturePolicy::Auto => {
                CheckResult::ok("Enabled (cosign verification for signed registries)")
            }
        }
    }
}

/// Warns when an unsigned non-built-in plugin is running its screens in-app
/// (with same-origin access to the signed-in user's session).
struct UnsignedInAppCheck {
    id: String,
    name: String,
}

#[async_trait]
impl Check for UnsignedInAppCheck {
    fn id(&self) -> String {
        format!("unsigned-in-app:{}", self.id)
    }
    fn label(&self) -> String {
        format!("{} screen trust", self.name)
    }
    fn severity(&self) -> Severity {
        Severity::Warning
    }
    async fn run(&self) -> CheckResult {
        CheckResult::failed(
            "Running in-app (same-origin access as the signed-in user) with no trusted signer. Switch it to Framed in Plugins -> Settings unless you trust this build.",
        )
    }
}

/// A plugin's required need: for each of its media types (or for any, if
/// it names none), some plugin serves it (`broker::serving`: offering it,
/// set up and switched on).
struct RequiredNeed {
    plugin: Arc<Plugin>,
    need: palantarr_sdk::NeededCapability,
    state: crate::api::AppState,
}

#[async_trait]
impl Check for RequiredNeed {
    fn id(&self) -> String {
        format!("need:{}:{}", self.plugin.manifest.id, self.need.capability)
    }
    fn label(&self) -> String {
        format!("{} needs {}", self.plugin.manifest.name, self.need.capability)
    }
    fn severity(&self) -> Severity {
        Severity::Warning
    }
    async fn run(&self) -> CheckResult {
        use crate::broker::Types;
        let (id, capability) = (self.plugin.manifest.id.as_str(), self.need.capability.as_str());
        // Each media type it names is met on its own; with none, any is.
        let each: Vec<(Types, &str)> = match self.need.media_types.as_slice() {
            [] => vec![(Types::All, "")],
            types => types.iter().map(|t| (Types::one(t), t.as_str())).collect(),
        };
        let mut providers: Vec<String> = vec![];
        let mut unmet: Vec<&str> = vec![];
        for (types, named) in &each {
            let Ok(serving) = crate::broker::serving(&self.state, &[id], capability, types, None).await else {
                return CheckResult::failed("The provider order can't be read: see the server log.");
            };
            if serving.ready.is_empty() {
                unmet.push(named);
            }
            for p in serving.ready {
                if !providers.contains(&p.manifest.id) {
                    providers.push(p.manifest.id.clone());
                }
            }
        }
        if unmet.is_empty() {
            return CheckResult::ok(format!("Offered by {}", providers.join(", ")));
        }
        let types = match unmet.as_slice() {
            [""] => String::new(),
            t => format!(" for {}", t.join(", ")),
        };
        CheckResult::failed(format!(
            "No plugin set up and switched on offers {capability}{types}, and {} can't work without it: install one that does, set it up, or switch it on.",
            self.plugin.manifest.name
        ))
    }
}

/// Checks whether the configured OpenTelemetry OTLP collector endpoint is
/// reachable (only registered when `OTEL_EXPORTER_OTLP_ENDPOINT` is set).
struct ObservabilityCheck {
    endpoint: String,
    http: reqwest::Client,
}

#[async_trait]
impl Check for ObservabilityCheck {
    fn id(&self) -> String {
        "observability".into()
    }
    fn label(&self) -> String {
        "Observability exporter".into()
    }
    fn severity(&self) -> Severity {
        Severity::Warning
    }
    async fn run(&self) -> CheckResult {
        // Any HTTP response from the collector (including 404/405 on `/`)
        // confirms network and listener reachability; only connection/DNS/
        // timeout errors indicate an unreachable exporter.
        match self.http.get(&self.endpoint).timeout(Duration::from_secs(3)).send().await {
            Ok(_) => CheckResult::ok(format!("Reachable at {}", self.endpoint)),
            Err(e) => CheckResult::failed(format!("OTLP endpoint {} unreachable: {e}", self.endpoint)),
        }
    }
}

/// Warns whenever any custom frontend has opt-in public (unauthenticated) access enabled.
struct PublicFrontendsCheck {
    store: Store,
}

#[async_trait]
impl Check for PublicFrontendsCheck {
    fn id(&self) -> String {
        "public-frontends".into()
    }
    fn label(&self) -> String {
        "Public frontends".into()
    }
    fn severity(&self) -> Severity {
        Severity::Warning
    }
    async fn run(&self) -> CheckResult {
        match crate::frontends::public_frontends(&self.store).await {
            Err(e) => CheckResult::failed(format!("Custom frontends can't be read: {e}")),
            Ok(list) if list.is_empty() => CheckResult::ok("None (all frontends require sign-in)"),
            Ok(list) => {
                let paths: Vec<String> = list.iter().map(|f| format!("/p/{} ({})", f.slug, f.name)).collect();
                CheckResult::failed(format!(
                    "{} frontend(s) exposed without sign-in: {}. Ensure your reverse proxy strips X-Auth-Request-* headers on /p/ and /api/v1/public/.",
                    list.len(),
                    paths.join(", ")
                ))
            }
        }
    }
}

/// Whether a report says where plugins live: only to who may manage them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Addresses {
    Shown,
    Hidden,
}

impl Addresses {
    /// For who may manage plugins, or not.
    pub fn for_user(user: &crate::auth::User) -> Self {
        if user.may("manage_plugins") { Addresses::Shown } else { Addresses::Hidden }
    }

    /// ` at <url>`, if shown.
    fn at(self, url: &str) -> String {
        match self {
            Addresses::Shown => format!(" at {url}"),
            Addresses::Hidden => String::new(),
        }
    }
}

/// The Doctor's answer, NDJSON (`application/x-ndjson`): each check's report
/// as it finishes, then the summary (`health`, `checked_at`). The checks run
/// in a task of their own, under `doctor.report`, and stop when nobody reads.
pub fn streamed(s: crate::api::AppState, addresses: Addresses) -> Response {
    use tracing::Instrument as _;
    let (tx, rx) = tokio::sync::mpsc::channel::<Vec<u8>>(16);
    let run = async move {
        let mut lines = std::pin::pin!(doctor(&s, addresses).await.stream(chrono::Utc::now().to_rfc3339()));
        while let Some(line) = lines.next().await {
            if let Line::Check(c) = &line {
                crate::telemetry::record_doctor_check(c);
            }
            let mut bytes = serde_json::to_vec(&line).expect("a Doctor line is plain JSON");
            bytes.push(b'\n');
            if tx.send(bytes).await.is_err() {
                break;
            }
        }
    };
    tokio::spawn(run.instrument(tracing::info_span!("doctor.report")));
    let body = futures::stream::unfold(rx, |mut rx| async move { Some((Ok::<_, Infallible>(rx.recv().await?), rx)) });
    let headers = [
        (header::CONTENT_TYPE, "application/x-ndjson"),
        // A proxy (nginx) passes each line on as it comes.
        (HeaderName::from_static("x-accel-buffering"), "no"),
    ];
    (headers, Body::from_stream(body)).into_response()
}

/// A Doctor over the core, its plugin hosts, and every plugin that has
/// registered: from the check keys plugins registered, so one that stops
/// answering fails rather than vanishes. Plugins' URLs as `addresses` says.
pub async fn doctor(s: &crate::api::AppState, addresses: Addresses) -> Doctor {
    let (registry, store, users, login, trust) = (&s.registry, &s.store, &s.users, &s.login(), &s.trust);
    let live = registry.live();
    let stored = crate::trust::Stored::read(store).await;
    let http = registry.http().clone();
    let mut checks: Vec<Arc<dyn Check>> = vec![
        Arc::new(StoreAnswers { store: store.clone() }),
        Arc::new(StoreKept { store: store.clone() }),
        Arc::new(Admins { store: store.clone(), users: users.clone() }),
        Arc::new(login.clone()),
        Arc::new(PluginHostCheck { installer: s.installer.clone() }),
        Arc::new(SignaturePolicyCheck),
        Arc::new(PublicFrontendsCheck { store: store.clone() }),
        Arc::new(AnyPlugins { count: live.len() }),
        Arc::new(FieldsAgree { conflicts: palantarr_sdk::field_conflicts(live.iter().map(|p| &p.manifest)) }),
        Arc::new(crate::update_check::UpdateCheck::from_env()),
    ];
    let record = crate::defaults::Record::load(store).await.map_err(|e| e.to_string());
    if !record.as_ref().is_ok_and(|r| r.installed.is_empty() && r.pending.is_empty()) {
        checks.push(Arc::new(DefaultPlugins { record }));
    }
    if let Some(endpoint) = palantarr_sdk::telemetry::otlp_endpoint() {
        checks.push(Arc::new(ObservabilityCheck { endpoint, http: http.clone() }));
    }
    checks.extend(s.clients.checks());
    checks.extend(registry.refused().into_iter().map(|r| Arc::new(CantRun(r)) as Arc<dyn Check>));
    // told: by the store's own check, failing when it can't say.
    let behind = store.data_versions().await.unwrap_or_default().into_iter().filter(|d| d.from_version.is_some());
    checks.extend(behind.map(|kept| {
        let running = registry.running(&kept.plugin);
        Arc::new(DataBehind { kept, running }) as Arc<dyn Check>
    }));
    checks.extend(waiting(s).await);
    for p in &live {
        for need in p.manifest.needs.iter().filter(|n| n.required) {
            checks.push(Arc::new(RequiredNeed { plugin: p.clone(), need: need.clone(), state: s.clone() }));
        }
        let row = stored.of(&p.manifest.id);
        let in_app = trust.in_app(&p.manifest.id, row);
        if in_app && !trust.trusted_signer(row) {
            checks.push(Arc::new(UnsignedInAppCheck { id: p.manifest.id.clone(), name: p.manifest.name.clone() }));
        }
    }
    // If the store can't say, the live plugins.
    let keys = store.check_keys().await.unwrap_or_default(); // told: by the store's own check
    // told: by the store's own check. Unread, none is said never to have come.
    let known = store.known_plugins().await.ok();
    checks.extend(known.as_ref().map(|known| missing(registry, known)).unwrap_or_default());
    let known = known.unwrap_or_default();
    let mut covered = std::collections::HashSet::new();
    for k in keys {
        let plugin = live.iter().find(|p| p.manifest.id == k.plugin);
        covered.insert(k.plugin.clone());
        let check: Option<Arc<dyn Check>> = match (k.key.split(':').next(), plugin) {
            (Some("plugin"), Some(p)) => {
                Some(Arc::new(PluginAnswers { plugin: p.clone(), http: http.clone(), addresses }))
            }
            (Some("plugin"), None) => known.iter().find(|kp| kp.id == k.plugin).map(|kp| {
                Arc::new(Quiet { plugin: kp.clone(), store: store.clone(), registry: registry.clone(), addresses })
                    as Arc<dyn Check>
            }),
            (Some("plugin-config"), Some(p)) => Some(Arc::new(PluginConfigured { plugin: p.clone() })),
            (Some("plugin-check"), Some(p)) => {
                let check = k.key.rsplit(':').next().unwrap_or_default().to_owned();
                Some(Arc::new(Declared {
                    plugin: p.clone(),
                    check,
                    label: k.label,
                    http: http.clone(),
                    answers: s.plugin_checks.clone(),
                }))
            }
            // A quiet plugin's other checks: its own check says it.
            _ => None,
        };
        checks.extend(check);
    }
    for p in live.into_iter().filter(|p| !covered.contains(&p.manifest.id)) {
        checks.push(Arc::new(PluginAnswers { plugin: p, http: http.clone(), addresses }));
    }
    Doctor::new(checks)
}
