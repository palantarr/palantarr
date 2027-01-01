//! The embedded server (desktop and Android): `palantarr-server` with its
//! in-process WebAssembly plugin host, on ephemeral loopback ports, backed by
//! a SQLite database and a `.wasm` plugins directory in:
//! - `<exe_dir>/data` if a `.portable` marker file sits next to the executable
//!   (for an AppImage, next to its file; or `PALANTARR_DATA_DIR` is set),
//! - otherwise the platform's user data directory (`%LOCALAPPDATA%\palantarr`
//!   on Windows, `~/Library/Application Support/palantarr` on macOS,
//!   `$XDG_DATA_HOME/palantarr` or `~/.local/share/palantarr` on Linux);
//!   on Android, `palantarr` in the app's own data folder (the shell's).
//!
//! Being the user's own machine, it has a launcher for plugins' approved
//! programs, those it fetches kept in the data folder's `programs`; on
//! Android one starting apps by intent instead ([`launcher`]).
//!
//! Connected to a server with a copy kept here, it follows that server
//! (`palantarr_server::follow`): the page talks to it, so it works offline,
//! and its user's documents go to and from the server as it can be reached.
//! Its launcher is this device's still: a plugin installed here launches here.
//! The server's library as last seen and the items kept offline are kept in
//! the data folder too (`palantarr_server::offline`).
//!
//! It bundles no plugins: on first start it installs [`ALWAYS`] (the plugin
//! store) and [`DEFAULT_PLUGINS`] from it, like any deployment's defaults (a first start
//! offline has none until it's online). Keeping a copy of a server, none:
//! its plugins come from that server, no registry asked
//! (`palantarr_server::follow`).

use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use palantarr_sdk::CarriedIndex;
use palantarr_server::{
    follow::Follow,
    launcher::{Apps, Launcher},
    offline::{Network, OnFetching},
    secrets::{Keys, Sealer},
    start::{self, StartError},
};

/// What every deployment runs: registry/index.yaml's `always: true`, written
/// here by .github/scripts/plugin-files.mjs.
pub const ALWAYS: [&str; 1] = ["registry"];

/// What every deployment installs by default: registry/index.yaml's
/// `default: true`, written here by .github/scripts/plugin-files.mjs.
pub const DEFAULT_PLUGINS: [&str; 3] = ["library", "calendar", "search"];

/// The registry index of the repository this build was made from, a
/// release's pinned to its own plugins (CI): an app has no image to carry it
/// in, so it's kept in its data folder ([`INDEX_FILE`]).
const INDEX: &str = include_str!("../../registry/index.yaml");

/// Where [`INDEX`] is written at each start, in the data folder.
const INDEX_FILE: &str = "registry-index.yaml";

/// The environment, and what the app decides where it's unset: its data in
/// `data_dir`, its sealing key and plugin token key beside it (the app is one
/// user's, on one machine), and, unless it keeps a `copy` of a server its
/// plugins come from, [`ALWAYS`] and [`DEFAULT_PLUGINS`] installed on first
/// start (`PALANTARR_DEFAULT_PLUGINS` set blank: none). The rest resolves as
/// any server's (`start::from_env`).
pub fn with_defaults<E: Fn(&str) -> Option<String>>(
    env: E,
    data_dir: &Path,
    copy: bool,
) -> impl Fn(&str) -> Option<String> + use<E> {
    let from_registry = if copy { vec![] } else { [&ALWAYS[..], &DEFAULT_PLUGINS].concat() };
    let beside = |file: &str| data_dir.join(file).display().to_string();
    let defaults = [
        ("PALANTARR_DATA_DIR", data_dir.display().to_string()),
        ("PALANTARR_SECRET_KEY_FILE", beside(KEY_FILE)),
        ("PALANTARR_PLUGIN_TOKEN_KEY_FILE", beside(PLUGIN_TOKEN_KEY_FILE)),
        ("PALANTARR_DEFAULT_PLUGINS", from_registry.join(",")),
    ];
    move |k| env(k).or_else(|| defaults.iter().find(|(name, _)| *name == k).map(|(_, v)| v.clone()))
}

/// Resolves the desktop data directory: explicit `PALANTARR_DATA_DIR`, portable
/// `<exe_dir>/data` when `<exe_dir>/.portable` exists, or OS app-data dir.
/// Android's is the app's own (`crate::data_dir`).
#[cfg(desktop)]
pub fn resolve_data_dir() -> Result<PathBuf, String> {
    let var = |k| std::env::var_os(k).map(PathBuf::from);
    let exe = std::env::current_exe().ok().map(|exe| installed(exe, var("APPDIR"), var("APPIMAGE")));
    resolve_data_dir_from(
        std::env::var("PALANTARR_DATA_DIR").ok(),
        exe.as_deref().and_then(Path::parent),
        std::env::var("LOCALAPPDATA").ok(),
        std::env::var("XDG_DATA_HOME").ok(),
        std::env::var("HOME").ok(),
    )
}

/// The file the user has of the app running as `exe`: itself, or the
/// `appimage` it runs from, unpacked to `appdir` (read-only, and another
/// each start). An AppImage that only started this app isn't it.
#[cfg(any(desktop, test))]
fn installed(exe: PathBuf, appdir: Option<PathBuf>, appimage: Option<PathBuf>) -> PathBuf {
    match (appdir, appimage) {
        (Some(dir), Some(file)) if exe.starts_with(&dir) => file,
        _ => exe,
    }
}

#[cfg(any(desktop, test))]
fn resolve_data_dir_from(
    env_data_dir: Option<String>,
    exe_dir: Option<&Path>,
    local_app_data: Option<String>,
    xdg_data_home: Option<String>,
    home: Option<String>,
) -> Result<PathBuf, String> {
    if let Some(dir) = env_data_dir.filter(|s| !s.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    if let Some(dir) = exe_dir
        && dir.join(".portable").exists()
    {
        return Ok(dir.join("data"));
    }
    #[cfg(target_os = "windows")]
    if let Some(base) = local_app_data.filter(|s| !s.is_empty()) {
        return Ok(PathBuf::from(base).join("palantarr"));
    }
    #[cfg(not(target_os = "windows"))]
    drop(local_app_data);
    #[cfg(target_os = "macos")]
    if let Some(h) = home.as_deref().filter(|s| !s.is_empty()) {
        return Ok(PathBuf::from(h).join("Library").join("Application Support").join("palantarr"));
    }
    if let Some(xdg) = xdg_data_home.filter(|s| !s.is_empty()) {
        return Ok(PathBuf::from(xdg).join("palantarr"));
    }
    if let Some(h) = home.filter(|s| !s.is_empty()) {
        return Ok(PathBuf::from(h).join(".local").join("share").join("palantarr"));
    }
    // A temporary folder would be cleared under the user, their data with it.
    Err("no folder of your own to keep palantarr's data in: set PALANTARR_DATA_DIR".into())
}

/// What the app lends its server of the device it's on; nothing on a
/// desktop, where the server does without.
#[derive(Clone, Default)]
pub struct Lent {
    /// The device's apps, for the launcher to start.
    pub apps: Option<Arc<dyn Apps>>,
    /// Whether its network is metered, for what's kept offline by a rule.
    pub network: Option<Arc<dyn Network>>,
    /// Told while it fetches what's kept offline, to keep the app running.
    pub fetching: Option<OnFetching>,
}

/// The embedded server, running: where its UI is, the instance's name, the
/// server it follows, and how to stop it.
pub struct Embedded {
    pub url: String,
    pub app_name: String,
    pub follows: Option<String>,
    /// Its plugins' API, for a test's plugin to register with.
    #[cfg_attr(not(test), expect(dead_code, reason = "a test's plugins register there"))]
    pub plugins: String,
    stop: tokio::sync::oneshot::Sender<()>,
    thread: std::thread::JoinHandle<()>,
}

impl Embedded {
    /// Stops the server and waits while it drains (`palantarr_server::DRAIN`
    /// at most): requests in flight and running jobs finish.
    pub fn stop(self) {
        let _ = self.stop.send(());
        if self.thread.join().is_err() {
            tracing::error!("the embedded server's thread panicked");
        }
    }
}

/// Starts `palantarr-server` (with the in-process Wasm plugin host enabled) on
/// a background Tokio runtime, its data in `data_dir`, prepared as any
/// server is (`start::prepare`) with the app's defaults; following the
/// server `follows`, when it keeps a copy of one; with what's `lent` of
/// the device.
pub fn start_embedded_server(data_dir: &Path, follows: Option<Follow>, lent: Lent) -> Result<Embedded, StartError> {
    let var = |k: &str| std::env::var(k).ok();
    let from_env = start::prepare(with_defaults(var, data_dir, follows.is_some()))?;
    spawn(carrying_its_index(from_env, data_dir), follows, lent)
}

/// `from_env`, its default plugins found in the index this build carries,
/// written to `data_dir`; where it can't be, in palantarr's own registry.
fn carrying_its_index(mut from_env: start::FromEnv, data_dir: &Path) -> start::FromEnv {
    let file = data_dir.join(INDEX_FILE);
    match std::fs::create_dir_all(data_dir).and_then(|()| std::fs::write(&file, INDEX)) {
        Ok(()) => from_env.defaults = from_env.defaults.carrying(&file),
        Err(e) => tracing::warn!(error = %e, file = %file.display(), "this build's registry index can't be kept"),
    }
    from_env
}

/// What the app's own secrets are sealed with: the embedded server's key.
pub fn sealer(data_dir: &Path) -> Result<Sealer, String> {
    let keys = Keys::from_env(with_defaults(|k| std::env::var(k).ok(), data_dir, false))?;
    keys.sealer.ok_or_else(|| "no key to seal with".into())
}

/// Following `server` for the app's one user, whose login there, if it has
/// one, is [`crate::sign_in`]'s.
pub fn following(server: &str) -> Follow {
    Follow::new(server, palantarr_server::auth::DEFAULT_USER)
}

/// What the server says when it's ready: its UI, its plugins' API, the instance's name.
type Ready = Result<(String, String, String), StartError>;

/// Runs a server for `from_env` on its own thread, once it's ready;
/// following `follows`, if given; with what's `lent` of the device.
pub fn spawn(from_env: start::FromEnv, follows: Option<Follow>, lent: Lent) -> Result<Embedded, StartError> {
    let followed = follows.as_ref().map(|f| f.server.clone());
    let (ready_tx, ready) = std::sync::mpsc::sync_channel::<Ready>(1);
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let thread = std::thread::Builder::new()
        .name("palantarr-embedded-server".into())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
                Ok(rt) => rt,
                Err(e) => {
                    let _ = ready_tx.send(Err(format!("tokio runtime: {e}").into()));
                    return;
                }
            };
            rt.block_on(async move {
                let stop = async move {
                    let _ = stopped.await;
                };
                if let Err(e) = run_server((from_env, follows, lent), ready_tx.clone(), stop).await {
                    tracing::error!(error = %e, "embedded server stopped with error");
                    let _ = ready_tx.send(Err(e));
                }
            });
        })
        .map_err(|e| format!("spawn embedded server thread: {e}"))?;

    let (url, plugins, app_name) = ready
        .recv_timeout(Duration::from_secs(30))
        .map_err(|e| format!("embedded server startup timed out: {e}"))??;
    Ok(Embedded { url, app_name, follows: followed, plugins, stop, thread })
}

async fn run_server(
    (start::FromEnv { data_dir, keys, defaults }, follows, lent): (start::FromEnv, Option<Follow>, Lent),
    ready: std::sync::mpsc::SyncSender<Ready>,
    stop: impl std::future::Future<Output = ()> + Send + 'static,
) -> Result<(), StartError> {
    let listener = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
        .await
        .map_err(|e| format!("bind UI port: {e}"))?;
    let plugin_listener = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
        .await
        .map_err(|e| format!("bind plugin port: {e}"))?;
    let ui_addr = listener.local_addr().map_err(|e| e.to_string())?;
    let plugin_addr = plugin_listener.local_addr().map_err(|e| e.to_string())?;
    let plugin_url = format!("http://{plugin_addr}");

    let mut given = given(data_dir.clone(), keys, plugin_url.clone(), lent.apps);
    given.follows = follows.map(|f| f.hiding_others_files(hides_others_files(std::env::consts::OS)));
    let carried = CarriedIndex { version: palantarr_server::version::version(), index: INDEX.into() };
    let state = start::state(given).await?.with_carried_index(carried);
    if let Some(copy) = state.follows.as_ref().and_then(Follow::offline) {
        if let Some(network) = lent.network {
            copy.on_network(network);
        }
        if let Some(told) = lent.fetching {
            copy.on_fetching(told);
        }
    }
    let app_name = start::app_name(&state).await;

    let ui_url = format!("http://{ui_addr}");
    tracing::info!(ui = %ui_url, plugins = %plugin_url, data_dir = ?data_dir, "embedded palantarr-server ready");
    let _ = ready.send(Ok((ui_url, plugin_url, app_name)));

    let started =
        start::Start { state, ui: listener, plugins: plugin_listener, defaults, jobs_every: start::JOBS_EVERY };
    start::run(started, stop).await.map_err(|e| format!("the embedded server stopped: {e}").into())
}

/// What the app decides for its server: one user, so no login; the Wasm
/// plugin host on; and a launcher ([`launcher`]), this being the user's own
/// machine, whether it's the server or keeps a copy of one.
fn given(data_dir: Option<PathBuf>, keys: Keys, plugin_url: String, apps: Option<Arc<dyn Apps>>) -> start::Given {
    start::Given {
        launcher: launcher(data_dir.as_deref(), std::env::consts::OS, apps),
        data_dir,
        sealer: keys.sealer,
        plugin_tokens: keys.plugin_tokens,
        require_auth: false,
        plugin_url,
        plugin_host: Some(true),
        follows: None,
    }
}

/// Whether `os` hides the files other programs keep in shared folders from
/// this app. Android does: what the app puts in Documents or Download is all
/// it sees there, without the all-files access it doesn't ask for.
fn hides_others_files(os: &str) -> bool {
    os == "android"
}

/// The launcher on `os`, the programs it fetches kept in the data folder's
/// [`PROGRAMS`] (none fetched where the data is kept in memory). On Android
/// one starting `apps` by intent (none without them): a program fetched
/// into the app's storage can't be run there (no `execve` of app files
/// from targetSdk 29).
fn launcher(data_dir: Option<&Path>, os: &str, apps: Option<Arc<dyn Apps>>) -> Option<Launcher> {
    if os == "android" {
        return apps.map(Launcher::starting_apps);
    }
    Some(match data_dir {
        Some(dir) => Launcher::default().keeping_programs_in(dir.join(PROGRAMS)),
        None => Launcher::default(),
    })
}

/// The key plugins' tokens are derived with, beside the data.
const PLUGIN_TOKEN_KEY_FILE: &str = ".plugin-token-key";
/// The desktop app's sealing key, in its own folder: one user, one machine.
const KEY_FILE: &str = ".secret-key";
/// Where the programs the launcher fetches are kept, in the data folder.
const PROGRAMS: &str = "programs";

#[cfg(test)]
mod tests {
    use palantarr_sdk::testing::{TempDir, env};

    use super::*;

    #[test]
    fn data_dir_prefers_env_then_portable_sentinel_then_os_default() {
        let tmp = TempDir::new("desktop-portable");
        let exe_dir = tmp.path().to_path_buf();
        std::fs::write(exe_dir.join(".portable"), "").unwrap();

        // 1. Explicit PALANTARR_DATA_DIR overrides .portable and OS defaults.
        let explicit = resolve_data_dir_from(
            Some("/custom/data".into()),
            Some(&exe_dir),
            Some("/localappdata".into()),
            Some("/xdg".into()),
            Some("/home/user".into()),
        )
        .unwrap();
        assert_eq!(explicit, PathBuf::from("/custom/data"));

        // 2. .portable marker beside executable uses <exe_dir>/data.
        let portable = resolve_data_dir_from(
            None,
            Some(&exe_dir),
            Some("/localappdata".into()),
            Some("/xdg".into()),
            Some("/home/user".into()),
        )
        .unwrap();
        assert_eq!(portable, exe_dir.join("data"));

        // 3. Without .portable, falls back to platform user data dir.
        std::fs::remove_file(exe_dir.join(".portable")).unwrap();
        let os_default = resolve_data_dir_from(
            None,
            Some(&exe_dir),
            Some("/localappdata".into()),
            Some("/home/user/.local/share".into()),
            Some("/home/user".into()),
        )
        .unwrap();
        assert_eq!(os_default.file_name().and_then(|n| n.to_str()), Some("palantarr"));
        assert_ne!(os_default, exe_dir.join("data"));

        // 4. Nowhere of the user's own: refused, never a temporary folder
        //    that's cleared under them.
        let nowhere = resolve_data_dir_from(None, Some(&exe_dir), None, None, None);
        assert!(nowhere.is_err_and(|e| e.contains("PALANTARR_DATA_DIR")));
    }

    #[test]
    fn an_appimage_is_portable_beside_its_own_file() {
        let file = PathBuf::from("/apps/palantarr.AppImage");
        let of = |exe: &str, appdir: Option<&str>| installed(exe.into(), appdir.map(PathBuf::from), Some(file.clone()));
        let unpacked = "/tmp/.mount_x/usr/bin/palantarr-desktop";
        assert_eq!(of(unpacked, Some("/tmp/.mount_x")), file);
        // Started by another AppImage, or not from one.
        assert_eq!(of("/usr/bin/palantarr-desktop", Some("/tmp/.mount_x")), Path::new("/usr/bin/palantarr-desktop"));
        assert_eq!(of(unpacked, None), Path::new(unpacked));
    }

    #[test]
    fn the_app_keeps_programs_under_its_data_folder_portable_beside_the_exe() {
        let programs = |data: &Path| {
            let from_env = start::from_env(with_defaults(env(&[]), data, false)).unwrap();
            let given = given(from_env.data_dir, from_env.keys, "http://127.0.0.1:1".into(), None);
            given.launcher.expect("the app's server has a launcher").programs_dir().map(Path::to_path_buf)
        };
        let tmp = TempDir::new("desktop-programs");
        let data = tmp.path().join("palantarr");
        assert_eq!(programs(&data), Some(data.join("programs")));

        let exe_dir = tmp.path().join("app");
        std::fs::create_dir_all(&exe_dir).unwrap();
        std::fs::write(exe_dir.join(".portable"), "").unwrap();
        let portable = resolve_data_dir_from(None, Some(&exe_dir), Some("/localappdata".into()), None, None).unwrap();
        assert_eq!(programs(&portable), Some(exe_dir.join("data").join("programs")));
    }

    /// A first start online installs a plugin; the next, with its source
    /// gone and nothing fetched, runs it from the portable data folder.
    #[tokio::test]
    async fn a_portable_app_starts_offline_with_its_plugins() {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };

        let built = palantarr_stack_tests::components::build(&["demo-books"]).unwrap();
        let module = std::fs::read(palantarr_stack_tests::components::path(&built, "demo-books")).unwrap();
        let fetched = Arc::new(AtomicUsize::new(0));
        let counted = fetched.clone();
        let source = axum::Router::new().route(
            "/demo-books.wasm",
            axum::routing::get(move || {
                counted.fetch_add(1, Ordering::SeqCst);
                let module = module.clone();
                async move { module }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = format!("http://{}/demo-books.wasm", listener.local_addr().unwrap());
        let online = tokio::spawn(async move { axum::serve(listener, source).await });

        let tmp = TempDir::new("desktop-offline");
        std::fs::write(tmp.path().join(".portable"), "").unwrap();
        let data = resolve_data_dir_from(None, Some(tmp.path()), None, None, None).unwrap();
        let start = || {
            let given = env(&[("PALANTARR_DEFAULT_PLUGINS", String::new())]);
            spawn(start::from_env(with_defaults(given, &data, false)).unwrap(), None, Lent::default()).unwrap()
        };
        let hosted = |url: String| async move {
            let status: serde_json::Value =
                reqwest::get(format!("{url}/api/v1/host")).await.unwrap().json().await.unwrap();
            status["plugins"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| p["id"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };

        let first = start();
        let install = serde_json::json!({ "id": "demo-books", "wasm": at, "require_signature": false });
        let res = reqwest::Client::new()
            .post(format!("{}/api/v1/host/install", first.url))
            .json(&install)
            .send()
            .await
            .unwrap();
        assert!(res.status().is_success(), "{}", res.text().await.unwrap());
        assert_eq!(hosted(first.url.clone()).await, ["demo-books"]);
        first.stop();

        online.abort();
        let _ = online.await;
        assert!(reqwest::get(&at).await.is_err(), "the source is gone");
        let second = start();
        let ids = hosted(second.url.clone()).await;
        second.stop();
        assert_eq!(ids, ["demo-books"], "started again from the data folder");
        assert_eq!(fetched.load(Ordering::SeqCst), 1, "fetched once, online");
        assert!(tmp.path().join("data").join("plugins").join("demo-books.wasm").is_file());
    }

    /// The apps of a phone with none installed.
    struct NoApps;

    impl Apps for NoApps {
        fn signer(&self, package: &str) -> Result<String, String> {
            Err(format!("{package} isn't installed"))
        }

        fn start(&self, intent: &palantarr_sdk::Intent) -> Result<(), String> {
            Err(format!("{} isn't installed", intent.package))
        }
    }

    /// Android forbids `execve` of a file in the app's storage (targetSdk
    /// ≥ 29): its launcher starts apps by intent, and without the app's
    /// Android plugin there's none. Elsewhere it runs files.
    #[test]
    fn the_apps_server_on_android_starts_apps_by_intent() {
        let tmp = TempDir::new("desktop-android-launcher");
        let apps = || Some(Arc::new(NoApps) as Arc<dyn Apps>);
        assert!(launcher(Some(tmp.path()), "android", apps()).is_some_and(|l| l.starts_apps()));
        assert!(launcher(Some(tmp.path()), "android", None).is_none());
        assert!(launcher(Some(tmp.path()), "linux", apps()).is_some_and(|l| !l.starts_apps()));
        assert!(launcher(None, "windows", None).is_some_and(|l| l.programs_dir().is_none()));
    }

    #[test]
    fn only_android_hides_other_programs_files() {
        assert!(hides_others_files("android"));
        assert!(!["linux", "windows", "macos"].into_iter().any(hides_others_files));
    }

    /// The app's broker grants: whether it has a launcher, and whether it
    /// starts apps; following `follows` if given.
    async fn launches(dir: &Path, follows: Option<&str>, apps: Option<Arc<dyn Apps>>) -> (bool, bool) {
        let given = env(&[("PALANTARR_DEFAULT_PLUGINS", String::new())]);
        let server = spawn(
            start::from_env(with_defaults(given, dir, false)).unwrap(),
            follows.map(following),
            Lent { apps, ..Lent::default() },
        )
        .unwrap();
        let grants: serde_json::Value =
            reqwest::get(format!("{}/api/v1/broker/grants", server.url)).await.unwrap().json().await.unwrap();
        server.stop();
        (grants["launcher"] == true, grants["apps"] == true)
    }

    #[tokio::test]
    async fn the_apps_server_offers_a_launcher() {
        let tmp = TempDir::new("desktop-launcher");
        assert_eq!(launches(tmp.path(), None, None).await, (true, false));
    }

    /// Client mode's launches go to this device: with a copy kept, the page
    /// talks to the embedded server, whose plugins launch on its launcher.
    #[tokio::test]
    async fn a_copy_kept_here_launches_on_this_device() {
        let tmp = TempDir::new("desktop-copy-launcher");
        let offline = Followed::offline().await;
        assert_eq!(launches(tmp.path(), Some(&offline.url()), None).await, (true, false));
    }

    #[tokio::test]
    async fn stopping_the_app_stops_its_server() {
        let server = spawn(
            start::from_env(env(&[("PALANTARR_DEFAULT_PLUGINS", String::new())])).unwrap(),
            None,
            Lent::default(),
        )
        .unwrap();
        let healthz = format!("{}/healthz", server.url);
        assert!(reqwest::get(&healthz).await.unwrap().status().is_success());
        server.stop();
        assert!(reqwest::get(&healthz).await.is_err(), "still serving once stopped");
    }

    #[test]
    fn the_defaults_are_the_stores_unless_the_environment_says() {
        let data = PathBuf::from("data");
        let stores = [&ALWAYS[..], &DEFAULT_PLUGINS[..]].concat().join(",");
        assert_eq!(with_defaults(env(&[]), &data, false)("PALANTARR_DEFAULT_PLUGINS"), Some(stores));
        let given = env(&[("PALANTARR_DEFAULT_PLUGINS", "registry, demo-books".into())]);
        assert_eq!(
            with_defaults(given, &data, false)("PALANTARR_DEFAULT_PLUGINS").as_deref(),
            Some("registry, demo-books")
        );
        let none = env(&[("PALANTARR_DEFAULT_PLUGINS", String::new())]);
        assert_eq!(with_defaults(none, &data, false)("PALANTARR_DEFAULT_PLUGINS").as_deref(), Some(""), "blank: none");
    }

    #[test]
    fn the_app_finds_its_default_plugins_in_the_index_it_was_built_with() {
        let tmp = TempDir::new("desktop-index");
        let data = tmp.path().join("palantarr");
        std::fs::create_dir_all(&data).unwrap();
        // An older version's, replaced.
        std::fs::write(data.join(INDEX_FILE), "version: 0").unwrap();
        let app = carrying_its_index(start::from_env(with_defaults(env(&[]), &data, false)).unwrap(), &data);
        let kept = data.join(INDEX_FILE);
        assert_eq!(std::fs::read_to_string(&kept).unwrap(), INDEX);
        let read = format!("{:?}", app.defaults);
        assert!(read.contains(&format!("{:?}", kept.display().to_string())), "{read}");
    }

    #[test]
    fn a_copy_asks_no_registry_for_plugins() {
        let data = PathBuf::from("data");
        assert_eq!(with_defaults(env(&[]), &data, true)("PALANTARR_DEFAULT_PLUGINS").as_deref(), Some(""));
        let given = env(&[("PALANTARR_DEFAULT_PLUGINS", "registry, demo-books".into())]);
        assert_eq!(
            with_defaults(given, &data, true)("PALANTARR_DEFAULT_PLUGINS").as_deref(),
            Some("registry, demo-books")
        );
    }

    #[test]
    fn without_keys_given_they_are_kept_beside_the_data_and_reloaded() {
        let tmp = TempDir::new("desktop-keys");
        let dir = tmp.path().to_path_buf();
        let first = start::from_env(with_defaults(env(&[]), &dir, false)).unwrap();
        assert!(dir.join(KEY_FILE).is_file() && dir.join(PLUGIN_TOKEN_KEY_FILE).is_file());
        let sealed = first.keys.sealer.as_ref().unwrap().seal("films:apiKey", "super-secret-value");

        let second = start::from_env(with_defaults(env(&[]), &dir, false)).unwrap();
        assert_eq!(second.keys.sealer.unwrap().open("films:apiKey", &sealed).as_deref(), Some("super-secret-value"));
        assert_eq!(second.keys.plugin_tokens.token("films"), first.keys.plugin_tokens.token("films"));
        assert_eq!(second.data_dir.as_deref(), Some(dir.as_path()));
    }

    #[test]
    fn the_environment_a_server_was_given_opens_its_secrets_here_too() {
        // A server's data, sealed under its key file, opened by the app
        // with the same environment.
        let tmp = TempDir::new("desktop-server-keys");
        let dir = tmp.path().to_path_buf();
        let data = dir.join("data").display().to_string();
        let key_file = dir.join("key").join("secret-key").display().to_string();
        let server_env = env(&[
            ("PALANTARR_DATA_DIR", data.clone()),
            ("PALANTARR_SECRET_KEY_FILE", key_file),
            ("PALANTARR_PLUGIN_TOKEN_KEY", "k3y".into()),
        ]);
        let server = start::from_env(&server_env).unwrap();
        let sealed = server.keys.sealer.unwrap().seal("films:apiKey", "hunter2");

        let app = start::from_env(with_defaults(server_env, Path::new("elsewhere"), false)).unwrap();
        assert_eq!(app.keys.sealer.unwrap().open("films:apiKey", &sealed).as_deref(), Some("hunter2"));
        let given = palantarr_server::plugin_tokens::PluginTokens::new("k3y");
        assert_eq!(app.keys.plugin_tokens.token("films"), given.token("films"));
        assert_eq!(app.data_dir, Some(PathBuf::from(data)));
        assert!(!Path::new("elsewhere").exists(), "nothing kept beside a folder it wasn't given");

        // PALANTARR_SECRET_KEY: the same key, nothing kept beside the data.
        let key = "0f".repeat(32);
        let sealed = palantarr_server::secrets::Sealer::from_key(&key).unwrap().seal("ctx", "val");
        let app = start::from_env(with_defaults(env(&[("PALANTARR_SECRET_KEY", key)]), &dir, false)).unwrap();
        assert_eq!(app.keys.sealer.unwrap().open("ctx", &sealed).as_deref(), Some("val"));
        assert!(!dir.join(KEY_FILE).exists());
    }

    // --- Keeping a copy of a server ---

    /// The server the app keeps a copy of, a real one: its store kept
    /// across going offline and back.
    struct Followed {
        addr: std::net::SocketAddr,
        store: palantarr_store::Store,
        serving: Option<(tokio::sync::oneshot::Sender<()>, tokio::task::JoinHandle<()>)>,
    }

    impl Followed {
        /// At an address nothing answers on, yet.
        async fn offline() -> Followed {
            let reserved = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = reserved.local_addr().unwrap();
            drop(reserved);
            Followed { addr, store: palantarr_store::Store::in_memory().await.unwrap(), serving: None }
        }

        fn url(&self) -> String {
            format!("http://{}", self.addr)
        }

        async fn online(&mut self) {
            use palantarr_server::{api, registry::Registry};
            let listener = tokio::net::TcpListener::bind(self.addr).await.unwrap();
            let app = api::router(api::AppState::new(Registry::new(), self.store.clone(), None, false));
            let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
            let served = axum::serve(listener, app).with_graceful_shutdown(async move {
                let _ = stopped.await;
            });
            self.serving = Some((stop, tokio::spawn(async move { served.await.unwrap() })));
        }

        async fn go_offline(&mut self) {
            let (stop, served) = self.serving.take().expect("online");
            stop.send(()).unwrap();
            served.await.unwrap();
        }

        async fn doc(&self, key: &str) -> Option<serde_json::Value> {
            let saves = palantarr_store::plugin_data::Scope { plugin: "games", owner: "default" };
            self.store.doc(saves, "saves", key).await.unwrap().map(|d| d.value)
        }
    }

    /// A plugin of the device's keeping the user's saves, which follow them.
    struct Games;

    #[async_trait::async_trait]
    impl palantarr_sdk::runtime::Plugin for Games {
        fn manifest(&self) -> palantarr_sdk::Manifest {
            palantarr_sdk::Manifest {
                user_collections: vec![palantarr_sdk::UserCollection::new("saves")],
                ..palantarr_sdk::Manifest::new("games", "Games", "1")
            }
        }
    }

    /// The app keeping a copy of `followed` in `data`, its plugin registered.
    struct Copy {
        app: Embedded,
        _games: palantarr_sdk::runtime::Served,
        http: reqwest::Client,
    }

    impl Copy {
        async fn of(followed: &Followed, data: &Path) -> Copy {
            let given = || env(&[("PALANTARR_DEFAULT_PLUGINS", String::new())]);
            let app = spawn(
                start::from_env(with_defaults(given(), data, false)).unwrap(),
                Some(following(&followed.url())),
                Lent::default(),
            );
            let app = app.unwrap();
            let token = start::from_env(with_defaults(given(), data, false)).unwrap().keys.plugin_tokens.token("games");
            let games = palantarr_sdk::runtime::bind().await.unwrap().serve(Games, &app.plugins, Some(token));
            games.host.register().await.unwrap();
            Copy { app, _games: games, http: reqwest::Client::new() }
        }

        /// A save written here, as the game's plugin keeps it.
        async fn save(&self, key: &str, value: serde_json::Value) {
            let body = serde_json::json!({ "body": value.to_string(), "written_at": chrono::Utc::now() });
            let url = format!("{}/api/v1/sync/docs/games/saves/{key}", self.app.url);
            assert!(self.http.put(url).json(&body).send().await.unwrap().status().is_success());
        }

        /// The save kept here.
        async fn saved(&self, key: &str) -> Option<serde_json::Value> {
            let url = format!("{}/api/v1/sync/changes", self.app.url);
            let page: serde_json::Value = self.http.get(url).send().await.unwrap().json().await.unwrap();
            let change = page["changes"].as_array().unwrap().iter().find(|c| c["key"] == key)?.clone();
            change["body"].as_str().map(|b| serde_json::from_str(b).unwrap())
        }

        /// A pass now, as before a game starts or after it closes: the status.
        async fn sync_now(&self) -> serde_json::Value {
            let r = self.http.post(format!("{}/api/v1/sync/now", self.app.url)).send().await.unwrap();
            assert!(r.status().is_success(), "{}", r.status());
            r.json().await.unwrap()
        }
    }

    /// The app writes a document while the server it follows is offline:
    /// it waits, said in the status, and goes once the server is back.
    #[tokio::test]
    async fn a_document_written_offline_reaches_the_server_when_back_online() {
        let tmp = TempDir::new("desktop-copy-offline");
        let mut followed = Followed::offline().await;
        let copy = Copy::of(&followed, tmp.path()).await;

        copy.save("notes", serde_json::json!({ "text": "on the train" })).await;
        let offline = copy.sync_now().await;
        assert!(offline["error"].as_str().is_some_and(|e| e.contains("unreachable")), "{offline}");
        assert_eq!((&offline["pending"], &offline["following"]), (&serde_json::json!(1), &followed.url().into()));

        followed.online().await;
        let online = copy.sync_now().await;
        copy.app.stop();
        assert_eq!((&online["pending"], &online["error"]), (&serde_json::json!(0), &serde_json::Value::Null));
        assert_eq!(followed.doc("notes").await, Some(serde_json::json!({ "text": "on the train" })));
    }

    /// A game's save: pulled before the game starts, written on the train
    /// when it closes, and uploaded when the server is back.
    #[tokio::test]
    async fn a_save_made_offline_uploads_when_back_online() {
        let tmp = TempDir::new("desktop-copy-save");
        let mut followed = Followed::offline().await;
        let saves = palantarr_store::plugin_data::Scope { plugin: "games", owner: "default" };
        followed.store.put_doc(saves, "saves", "zelda", &serde_json::json!("slot 1"), None).await.unwrap().unwrap();
        followed.online().await;
        let copy = Copy::of(&followed, tmp.path()).await;

        copy.sync_now().await;
        assert_eq!(copy.saved("zelda").await, Some(serde_json::json!("slot 1")), "pulled before it starts");

        followed.go_offline().await;
        copy.save("zelda", serde_json::json!("slot 2")).await;
        let closed = copy.sync_now().await;
        assert_eq!(closed["pending"], 1, "{closed}");
        assert!(closed["error"].is_string(), "{closed}");

        followed.online().await;
        let back = copy.sync_now().await;
        copy.app.stop();
        assert_eq!(back["pending"], 0, "{back}");
        assert_eq!(followed.doc("zelda").await, Some(serde_json::json!("slot 2")));
    }
}
