//! How a server runs, whichever binary starts it: the deployment's
//! `palantarr-server` and the desktop app's embedded one.

use std::{fmt, future::Future, path::PathBuf, time::Duration};

use palantarr_sdk::under_way::to_its_end;
use tokio::net::TcpListener;

use crate::{
    api,
    defaults::DefaultPlugins,
    plugin_host,
    plugin_tokens::PluginTokens,
    registry::Registry,
    secrets::{Keys, Sealer},
    telemetry,
};

/// What the environment decides for a server, read through `var`: where its
/// data lives (`PALANTARR_DATA_DIR`), its sealing key and plugin token key (see
/// [`Keys::from_env`]) and its first-start installs (see
/// [`DefaultPlugins::from_env`]). A binary with defaults of its own (the
/// desktop app's folder and key files) answers for what the environment
/// leaves unset, so the same environment means the same server.
pub struct FromEnv {
    pub data_dir: Option<PathBuf>,
    pub keys: Keys,
    pub defaults: DefaultPlugins,
}

/// Why a server didn't start, as said to whoever started it.
#[derive(Debug)]
pub enum StartError {
    /// The data in `dir` is another version's. How to begin again is the
    /// binary's to say: only it knows whether its user can reach the files
    /// ([`StartError::for_operator`]) or not ([`set_aside`]).
    OtherVersion {
        said: String,
        dir: String,
    },
    Other(String),
}

impl fmt::Display for StartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OtherVersion { said, .. } | Self::Other(said) => f.write_str(said),
        }
    }
}

impl From<String> for StartError {
    fn from(said: String) -> Self {
        Self::Other(said)
    }
}

impl StartError {
    /// As said to whoever runs the server, who can reach its files: with how
    /// to begin again, for another version's data.
    pub fn for_operator(self) -> anyhow::Error {
        let Self::OtherVersion { dir, .. } = &self else { return anyhow::Error::msg(self.to_string()) };
        let (db, files) = (palantarr_store::DB_FILE, palantarr_store::FILES_DIR);
        anyhow::Error::msg(format!(
            "{self} To begin again, stop palantarr and move {db}, {db}-wal, {db}-shm and {files} (those there are) out \
             of {dir}."
        ))
    }
}

/// Moves another version's data aside, to begin again, for a user who can't
/// reach its files (the app's).
pub use palantarr_store::set_aside;

/// A one-off command in `args` (`plugin-token`, `secret-manifest`,
/// `backup`, `restore`, `check`), run, and what it prints; none for anything
/// else, which is the server.
pub async fn command(args: &[String], var: impl Fn(&str) -> Option<String>) -> Option<Result<String, String>> {
    if let Some(said) =
        crate::plugin_tokens::command(args, &var).or_else(|| crate::secret_manifest::command(args, &var))
    {
        return Some(said);
    }
    // The key the server would use: given, or in its file.
    let admin_key = crate::secrets::given_key(&var);
    let data_dir = var("PALANTARR_DATA_DIR").map(PathBuf::from);
    let done = crate::admin::run(args, data_dir.as_deref(), admin_key).await?;
    Some(done.map(|()| String::new()))
}

/// The logging and telemetry every binary's server has, from the
/// environment (`RUST_LOG`, `PALANTARR_LOG_FORMAT`, OTLP: see
/// [`palantarr_sdk::telemetry`]); kept until the server stops, when what's
/// pending is sent. Set up first, before anything logs.
pub fn telemetry() -> palantarr_sdk::telemetry::TelemetryGuard {
    palantarr_sdk::telemetry::init("palantarr-server", crate::log::recent())
}

/// What every binary does before its server binds: the environment read
/// ([`from_env`]) and checked, so a server never starts on a setting it
/// doesn't understand (`PALANTARR_VERIFY_SIGNATURES`: auto, strict or false).
pub fn prepare(var: impl Fn(&str) -> Option<String>) -> Result<FromEnv, String> {
    crate::signing::SignaturePolicy::parse(var("PALANTARR_VERIFY_SIGNATURES").as_deref())?;
    require_auth(&var)?;
    from_env(var)
}

/// The instance's name (branding's, trimmed), for a window's title; the
/// default where it can't be read (said).
pub async fn app_name(state: &api::AppState) -> String {
    match crate::branding::resolve_current(state).await {
        Ok(branding) => branding.app_name,
        Err(e) => {
            tracing::error!(error = %e, "branding can't be read: the default name it is");
            crate::branding::DEFAULT_APP_NAME.to_owned()
        }
    }
}

pub fn from_env(var: impl Fn(&str) -> Option<String>) -> Result<FromEnv, String> {
    Ok(FromEnv {
        data_dir: var("PALANTARR_DATA_DIR").filter(|v| !v.trim().is_empty()).map(PathBuf::from),
        keys: Keys::from_env(&var)?,
        defaults: DefaultPlugins::from_env(&var),
    })
}

/// What a binary decides for its server; the rest comes from the
/// environment, the same for every binary (see [`state`]).
pub struct Given {
    /// Where the database lives; none, it's kept in memory.
    pub data_dir: Option<PathBuf>,
    pub sealer: Option<Sealer>,
    /// What plugins' tokens are derived with: every server has a key.
    pub plugin_tokens: PluginTokens,
    pub require_auth: bool,
    /// The plugins' API, as plugins the server hosts reach it.
    pub plugin_url: String,
    /// The WebAssembly plugin host on or off, over the environment.
    pub plugin_host: Option<bool>,
    /// Runs plugins' approved programs (see [`crate::launcher`]): the
    /// desktop app's, on the user's own machine; never a container's.
    pub launcher: Option<crate::launcher::Launcher>,
    /// The server this one follows (see [`crate::follow`]): the desktop
    /// app's, keeping a copy of a server it connects to. None, the
    /// environment's (`PALANTARR_FOLLOWS`), if any.
    pub follows: Option<crate::follow::Follow>,
}

/// The server's state: its store, its plugin host and installer, and
/// `PALANTARR_LIBRARY_CACHE_MB`, `PALANTARR_ADMINS`, `PALANTARR_TRUSTED_SIGNERS` (and the signer of the
/// registry this build came with), the branding overrides, the media
/// address ([`crate::media_address`]) and
/// `PALANTARR_PUBLISHED_ON`, and the server it follows (given, else
/// `PALANTARR_FOLLOWS`: see [`crate::follow::Follow::from_env`]). Plugin ids are bound to where
/// they last registered from. With `PALANTARR_PLUGIN_TOKEN_DIR`, each of
/// `PALANTARR_DEPLOYED_PLUGINS`' tokens is written there (Compose's plugins
/// each mount their own); those in `PALANTARR_EXPECTED_PLUGINS`, or all of
/// them, are to register.
pub async fn state(given: Given) -> Result<api::AppState, StartError> {
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let deployed = crate::plugin_tokens::deployed(var);
    if let Some(dir) = var("PALANTARR_PLUGIN_TOKEN_DIR") {
        given.plugin_tokens.write(std::path::Path::new(&dir), &deployed)?;
    }
    let mut host_cfg = plugin_host::HostConfig::from_env(given.data_dir.clone());
    host_cfg.server_plugin_url = Some(given.plugin_url);
    host_cfg.sealer = given.sealer.clone();
    if let Some(on) = given.plugin_host {
        host_cfg.enabled = on;
    }
    plugin_host::check_startup(&host_cfg)?;

    let libraries = megabytes(var, "PALANTARR_LIBRARY_CACHE_MB", crate::media::LIBRARIES_MAX as u64)?;
    let reserve = megabytes(var, "PALANTARR_DATA_RESERVE_MB", palantarr_store::user_files::RESERVE)?;
    let limits = palantarr_store::user_files::FileLimits { reserve, ..Default::default() };
    let store = store(given.data_dir.as_deref()).await?.limiting_files(limits);
    if given.sealer.is_none() {
        tracing::warn!("no PALANTARR_SECRET_KEY: plugins' secrets can't be stored in palantarr");
    }
    let registry = Registry::new();
    registry.expecting(crate::plugin_tokens::expected(var, &deployed));
    registry.deployed(deployed);
    let host_enabled = host_cfg.enabled;
    let follow = followed(given.follows, given.data_dir.as_deref(), var, given.require_auth)?;
    host_cfg.follows = follow.as_ref().map(|f| f.server.clone());
    let host = plugin_host::PluginHost::start(host_cfg, registry.clone(), store.clone()).await?;
    let k8s =
        crate::k8s_installer::K8sInstaller::from_env(registry.clone(), store.clone(), given.plugin_tokens.clone())?;
    if let Some(k8s) = k8s.clone() {
        // A restore onto a new cluster: its plugins' pods deployed again.
        tokio::spawn(async move {
            for (plugin, error) in k8s.restore().await {
                tracing::error!(%plugin, %error, "not deployed again");
            }
        });
    }
    let admins = admins(given.require_auth, var("PALANTARR_ADMINS").as_deref())?;
    let login_secret = login_secret(given.require_auth, var("PALANTARR_LOGIN_SECRET"))?;
    let clients = crate::clients::Clients::new(
        crate::clients::Wanted::from_env(var)?,
        given.data_dir.as_ref().map(|dir| dir.join(CLIENTS)),
        crate::version::version(),
        store.clone(),
    );
    let signers = signers(var("PALANTARR_TRUSTED_SIGNERS").as_deref(), palantarr_sdk::index::BUNDLED_INDEX).await?;
    tracing::info!(
        require_auth = given.require_auth,
        admins = admins.len(),
        data_dir_configured = given.data_dir.is_some(),
        plugin_host = host_enabled,
        k8s_installer = k8s.is_some(),
        otlp_configured = palantarr_sdk::telemetry::otlp_endpoint().is_some(),
        log_format = palantarr_sdk::telemetry::log_format(),
        "effective startup config"
    );
    let mut state = api::AppState::new(registry, store, Some(given.plugin_tokens), given.require_auth)
        .with_trusted_signers(signers)
        .with_admins(admins)
        .with_host(host)
        .with_clients(clients)
        .with_k8s_installer(k8s)
        .with_branding_overrides(crate::branding::BrandingOverrides::from_env())
        .with_media_address(crate::media_address::Deployed::from_env(var)?)
        .with_published_on(var("PALANTARR_PUBLISHED_ON").as_deref())
        .with_library_cache(usize::try_from(libraries).unwrap_or(usize::MAX));
    if let Some(dir) = &given.data_dir {
        state = state.with_file_sets(crate::file_sets::FileSets::keeping_in(dir.join(FILE_SETS)));
    }
    state = with_optional(state, given.sealer, given.launcher, login_secret);
    if let Some(follow) = follow {
        state = state.following(follow);
    }
    state.recall_plugins().await.map_err(|e| e.to_string())?;
    Ok(state)
}

/// How many bytes `name` says, in megabytes; `unset`, unset.
pub fn megabytes(var: impl Fn(&str) -> Option<String>, name: &str, unset: u64) -> Result<u64, String> {
    let Some(mb) = var(name).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty()) else {
        return Ok(unset);
    };
    mb.parse::<u64>()
        .ok()
        .and_then(|mb| mb.checked_mul(1 << 20))
        .ok_or_else(|| format!("{name}={mb:?}: a whole number of megabytes"))
}

/// Where plugins' file sets are kept, in the data folder.
const FILE_SETS: &str = "file-sets";
/// Where palantarr's own apps are.
const CLIENTS: &str = "clients";

/// The server followed (given, else `PALANTARR_FOLLOWS`), keeping its copy
/// (the listing, items kept offline, thumbnails of art for titles not held
/// to `PALANTARR_ART_CACHE_MB`) beside the data when there's a folder.
fn followed(
    given: Option<crate::follow::Follow>,
    data_dir: Option<&std::path::Path>,
    var: impl Fn(&str) -> Option<String>,
    require_auth: bool,
) -> Result<Option<crate::follow::Follow>, String> {
    let art_cap = crate::offline::art_cap(&var)?;
    let Some(follow) = (match given {
        Some(follow) => Some(follow),
        None => crate::follow::Follow::from_env(var, require_auth)?,
    }) else {
        return Ok(None);
    };
    match data_dir {
        Some(dir) => follow.keeping_in(dir, art_cap).map(Some),
        None => {
            tracing::warn!("no PALANTARR_DATA_DIR: nothing of the server followed is kept offline");
            Ok(Some(follow))
        }
    }
}

/// The parts a server has only when given: the secrets' key, a launcher
/// (the desktop app's), the login's secret.
fn with_optional(
    mut state: api::AppState,
    sealer: Option<crate::secrets::Sealer>,
    launcher: Option<crate::launcher::Launcher>,
    login_secret: Option<String>,
) -> api::AppState {
    if let Some(sealer) = sealer {
        state = state.with_sealer(sealer);
    }
    if let Some(launcher) = launcher {
        state = state.with_launcher(launcher);
    }
    if let Some(secret) = login_secret {
        state = state.with_login_secret(secret);
    }
    state
}

/// The store in `data_dir`, else one in memory, lost on restart (said).
async fn store(data_dir: Option<&std::path::Path>) -> Result<palantarr_store::Store, StartError> {
    let Some(dir) = data_dir else {
        tracing::warn!("no PALANTARR_DATA_DIR: settings are kept in memory and lost on restart");
        return palantarr_store::Store::in_memory().await.map_err(|e| e.to_string().into());
    };
    let store = palantarr_store::Store::open(dir).await.map_err(|e| {
        let said = e.to_string();
        match e {
            palantarr_store::StoreError::OtherVersion { dir, .. } => StartError::OtherVersion { said, dir },
            _ => StartError::Other(format!("open the store: {said}")),
        }
    })?;
    tracing::info!(db = %store.path().unwrap_or(dir).display(), "storage");
    Ok(store)
}

/// Whose signature earns a plugin the in-app default: the deployment's
/// `trusted` signers, and those of the registry this build came with at
/// `bundled` (palantarr's own, and each it names). A build without that index trusts the
/// deployment's alone (said); one it can't read is refused, never its
/// signer dropped unsaid.
async fn signers(trusted: Option<&str>, bundled: &str) -> Result<Vec<palantarr_sdk::ExpectedSigner>, String> {
    let mut signers = crate::trust::signers_from(trusted)?;
    if tokio::fs::try_exists(crate::plugin_index::file_path(bundled)).await.is_ok_and(|there| !there) {
        tracing::info!(index = bundled, "no bundled registry index: the trusted signers are the deployment's");
        return Ok(signers);
    }
    signers.extend(
        crate::plugin_index::signers(bundled)
            .await
            .map_err(|e| format!("the bundled registry index ({bundled}): {e}"))?,
    );
    Ok(signers)
}

/// The deployment's admins, from `PALANTARR_ADMINS` (comma-separated).
/// Behind a login it must name at least one, or whoever signed in first
/// would be admin; without one, everyone is the one `default` admin.
pub fn admins(require_auth: bool, given: Option<&str>) -> Result<Vec<String>, String> {
    let admins: Vec<String> =
        given.unwrap_or_default().split(',').map(str::trim).filter(|a| !a.is_empty()).map(str::to_owned).collect();
    if require_auth && admins.is_empty() {
        return Err("PALANTARR_REQUIRE_AUTH=true needs PALANTARR_ADMINS: name the admins' emails, comma-separated (or whoever signed in first would be admin)"
            .into());
    }
    Ok(admins)
}

/// The login secret (`PALANTARR_LOGIN_SECRET`): what the login's side
/// shows beside each user it passes on. Behind a login it's needed, or
/// anything reaching the UI's port could claim to be anyone.
pub fn login_secret(require_auth: bool, given: Option<String>) -> Result<Option<String>, String> {
    /// Shorter is guessable.
    const MIN_LEN: usize = 32;
    let given = given.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    match given {
        Some(s) if s.len() < MIN_LEN => Err(format!("PALANTARR_LOGIN_SECRET: {MIN_LEN} characters at least")),
        None if require_auth => Err("PALANTARR_REQUIRE_AUTH=true needs PALANTARR_LOGIN_SECRET: the web app sends \
             it beside each user, so nothing else reaching the UI's port names one"
            .into()),
        given => Ok(given),
    }
}

/// A switch in the environment, `name` set to `given`: `true`, `1`, `yes`
/// or `on` (any case), off for `false`, `0`, `no`, `off` or unset. Anything
/// else is refused, so a typo never turns the login off.
/// `PALANTARR_REQUIRE_AUTH` ([`flag`]); [`prepare`] refuses one it can't
/// read, so after it this is never an error.
pub fn require_auth(var: impl Fn(&str) -> Option<String>) -> Result<bool, String> {
    flag("PALANTARR_REQUIRE_AUTH", var("PALANTARR_REQUIRE_AUTH").as_deref())
}

pub fn flag(name: &str, given: Option<&str>) -> Result<bool, String> {
    let Some(given) = given else { return Ok(false) };
    match given.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Ok(true),
        "false" | "0" | "no" | "off" | "" => Ok(false),
        _ => Err(format!("{name}={given:?}: true or false (or 1/0, yes/no, on/off)")),
    }
}

/// Where the UI's port listens: `given` (`PALANTARR_UI_HOST`); else, behind
/// a login, every interface, and without one (everyone is admin) this
/// machine alone.
pub fn ui_host(given: Option<String>, require_auth: bool) -> String {
    given.unwrap_or_else(|| if require_auth { "0.0.0.0" } else { "127.0.0.1" }.into())
}

/// How often scheduled jobs are looked at.
pub const JOBS_EVERY: Duration = Duration::from_secs(5);

/// How often users' files no document names any more are dropped.
const FILES_TIDIED_EVERY: Duration = Duration::from_secs(3600);

/// A server ready to run: its state and its two bound ports.
pub struct Start {
    pub state: api::AppState,
    /// The UI's API.
    pub ui: TcpListener,
    /// The plugins' API.
    pub plugins: TcpListener,
    /// What to install on first start.
    pub defaults: DefaultPlugins,
    /// [`JOBS_EVERY`], but for tests.
    pub jobs_every: Duration,
}

/// One turn of `what`, done again and again: a panic in it is logged, and
/// the next is still taken.
pub(crate) async fn turn<T>(what: &str, work: impl Future<Output = T>) {
    if let Err(why) = to_its_end(work).await {
        tracing::error!(%what, %why, "stopped part way: taken up again next time");
    }
}

/// Runs the server until `stop`: its background loops (expiring plugins
/// and grants, plugins' scheduled jobs, following a server), its
/// first-start installs, and both ports. Without login, the desktop and
/// mobile apps may open it from their own origins; no other site may (see
/// [`api::cors`]).
pub async fn run(s: Start, stop: impl Future<Output = ()> + Send + 'static) -> std::io::Result<()> {
    let Start { state, ui, plugins, defaults, jobs_every } = s;

    let reaper = state.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(15));
        loop {
            tick.tick().await;
            turn("expiry", async {
                reaper.registry.expire();
                reaper.grants.expire();
                telemetry::record_registry_snapshot(&reaper.registry);
                telemetry::record_store_size(&reaper.store);
            })
            .await;
            tokio::spawn({
                let state = reaper.clone();
                async move { crate::sessions::expire(&state).await }
            });
        }
    });

    let files = state.store.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(FILES_TIDIED_EVERY);
        loop {
            tick.tick().await;
            turn("tidying users' files", async {
                if let Err(error) = files.tidy_user_files(chrono::Utc::now()).await {
                    tracing::warn!(%error, "users' files aren't tidied: tried again next time");
                }
            })
            .await;
        }
    });

    let jobs = state.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(jobs_every);
        // Skip the immediate boot tick so plugins finish registering first.
        tick.tick().await;
        loop {
            tick.tick().await;
            turn("the jobs", jobs.scheduler.tick(&jobs, chrono::Utc::now())).await;
        }
    });

    tokio::spawn(crate::my_data::tend(state.clone()));
    tokio::spawn(state.clients.clone().run());

    if state.follows.is_some() {
        tokio::spawn(crate::follow::run(state.clone()));
    }

    let plugin_api = api::plugin_router(state.clone());
    let mut app = api::router(state.clone());
    if !state.require_auth {
        app = app.layer(api::cors());
    }
    defaults.spawn(state.clone());
    crate::serve((ui, app), (plugins, plugin_api), state, stop).await
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::testing::{args, env};

    use super::*;

    #[tokio::test]
    async fn a_one_off_command_runs_and_anything_else_is_the_server() {
        let key = env(&[("PALANTARR_PLUGIN_TOKEN_KEY", "k3y".into())]);
        let token = command(&args(&["plugin-token", "acme"]), &key).await.unwrap().unwrap();
        assert_eq!(token, format!("{}\n", PluginTokens::new("k3y").token("acme")));
        assert!(command(&args(&["secret-manifest", "f"]), &key).await.unwrap().is_err());
        assert!(command(&args(&["backup", "-"]), &key).await.unwrap().is_err(), "no data dir");
        assert!(command(&args(&[]), &key).await.is_none());
        assert!(command(&args(&["serve"]), &key).await.is_none());
    }

    /// The bundled index's signer is trusted beside the deployment's; a
    /// build without one trusts the deployment's alone, and one it can't
    /// read stops the server rather than drop palantarr's own signer.
    #[tokio::test]
    async fn the_bundled_indexs_signer_is_trusted_and_a_malformed_one_refused() {
        let tmp = palantarr_sdk::testing::TempDir::new("bundled-index");
        let at = |name: &str, yaml: &str| {
            let path = tmp.path().join(name);
            std::fs::write(&path, yaml).unwrap();
            format!("file://{}", path.display())
        };
        let trusted = Some("https://issuer.example deployment");
        let theirs = crate::trust::signers_from(trusted).unwrap();

        let good = at("good.yaml", "version: 1\nsigner: {issuer: https://issuer.example, identity: ours}\n");
        let mut both = theirs.clone();
        both.push(palantarr_sdk::ExpectedSigner::new("https://issuer.example", "ours"));
        assert_eq!(signers(trusted, &good).await, Ok(both.clone()));

        // And the registries it names, each by the signer it gives.
        let named = "registries:\n  - {url: https://registry.example/i.yaml, signer: {issuer: https://issuer.example, identity: theirs}}\n";
        let naming =
            at("naming.yaml", &format!("{}{named}", std::fs::read_to_string(tmp.path().join("good.yaml")).unwrap()));
        both.push(palantarr_sdk::ExpectedSigner::new("https://issuer.example", "theirs"));
        assert_eq!(signers(trusted, &naming).await, Ok(both));

        let none = format!("file://{}", tmp.path().join("missing.yaml").display());
        assert_eq!(signers(trusted, &none).await, Ok(theirs));

        let malformed = at("malformed.yaml", "version: [not a number\n");
        let refused = signers(trusted, &malformed).await.unwrap_err();
        assert!(refused.contains("bundled"), "{refused}");
        let invalid = at("invalid.yaml", "version: 9\n");
        assert!(signers(trusted, &invalid).await.is_err(), "a format it doesn't read");
    }

    #[test]
    fn behind_a_login_the_proxy_has_a_secret() {
        assert_eq!(login_secret(false, None), Ok(None));
        assert!(login_secret(true, None).unwrap_err().contains("PALANTARR_LOGIN_SECRET"));
        assert!(login_secret(true, Some("  ".into())).is_err(), "blank");
        assert!(login_secret(true, Some("short".into())).is_err(), "guessable");
        let given = "0123456789abcdef0123456789abcdef";
        assert_eq!(login_secret(true, Some(format!(" {given}\n"))), Ok(Some(given.to_owned())), "trimmed");
        assert_eq!(login_secret(false, Some(given.into())), Ok(Some(given.to_owned())), "kept if given");
    }

    #[test]
    fn a_switch_is_on_or_off_or_refused() {
        let on = |v: &str| flag("PALANTARR_REQUIRE_AUTH", Some(v));
        for yes in ["true", "TRUE", "1", "yes", "On", " true "] {
            assert_eq!(on(yes), Ok(true), "{yes}");
        }
        for no in ["false", "0", "NO", "off"] {
            assert_eq!(on(no), Ok(false), "{no}");
        }
        assert_eq!(flag("PALANTARR_REQUIRE_AUTH", None), Ok(false), "unset");
        // A typo never means the login is off.
        let refused = on("ture").unwrap_err();
        assert!(refused.contains("PALANTARR_REQUIRE_AUTH") && refused.contains("ture"), "{refused}");
    }
}
