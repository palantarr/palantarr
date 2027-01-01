//! What stands beside a manager in the live long runs
//! ([`palantarr_managers_tests::long_run`]), each in its container and
//! seeing the runs' folders at [`SHARED`]: qBittorrent, fetching each
//! download from a web seed beside it, and Jellyfin or Komga, reading the
//! library; each through its plugin, a process of its own.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

use async_trait::async_trait;
use palantarr_e2e_integration::{
    BootedQBittorrent, BootstrappedMediaServer, DockerContainer, SHARED, boot_qbittorrent_sharing,
    bootstrap_jellyfin_sharing, form_encode, plugin,
    seed::{KOMGA_LOGIN, komga_seeing},
    serve_files,
    torrent::torrent,
};
use palantarr_managers_tests::long_run::beside::{Client, OFFERED, Reader};
use palantarr_sdk::{Release, protocol, testing::eventually_within};
use palantarr_stack_tests::Server;
use palantarr_store::plugin_settings::SettingChange;
use reqwest::Method;
use serde_json::{Value, json};

/// Where a run keeps the torrents of what it offers, in its folder.
const TORRENTS: &str = "torrents";

/// The name of the folder a run is in.
fn name_of(run: &Path) -> String {
    run.file_name().unwrap().to_string_lossy().into_owned()
}

/// The plugin of what's beside a run: the run's own, one at a time.
#[derive(Default)]
struct Mounted(Mutex<Option<plugin::Process>>);

impl Mounted {
    /// Runs `plugins/<id>` for `server`, its settings `values`, until the
    /// next is mounted.
    async fn mount(&self, server: &Server, id: &'static str, values: Value) {
        set(server, id, values).await;
        let binary = tokio::task::spawn_blocking(move || plugin::build(id)).await.unwrap();
        server.approve(&plugin::manifest(&binary)).await;
        let process = plugin::Process::start(&binary, id, &server.plugins);
        let there = async || server.state.registry.key_of(id).is_some();
        let (within, every) = (Duration::from_secs(30), Duration::from_millis(100));
        assert!(eventually_within(within, every, there, |t| *t).await, "{id} didn't register:\n{}", process.logs());
        *self.0.lock().unwrap() = Some(process);
    }
}

/// Stores the settings `values` of plugin `id`, before it runs.
async fn set(server: &Server, id: &str, values: Value) {
    for (setting, value) in values.as_object().unwrap() {
        let change = SettingChange::Set { id: setting, value: value.to_string(), secret: false };
        server.state.store.change_plugin_settings(id, &[change]).await.unwrap();
    }
}

/// What a server answers `asked`, of `path`, with `body` if any.
async fn answered(asked: reqwest::RequestBuilder, path: &str, body: Option<Value>) -> Value {
    let asked = match body {
        Some(body) => asked.json(&body),
        None => asked,
    };
    let r = asked.send().await.unwrap();
    assert!(r.status().is_success(), "{path}: {}", r.status());
    r.json().await.unwrap_or_default()
}

/// qBittorrent, and the web seed of what it fetches.
pub struct Torrents {
    qbt: BootedQBittorrent,
    seed: DockerContainer,
    plugin: Mounted,
}

impl Torrents {
    /// Both, seeing the runs' folders in `root`.
    pub async fn boot(root: &Path) -> Self {
        Self {
            qbt: boot_qbittorrent_sharing(true, Some(root)).await,
            seed: serve_files(root, None).await,
            plugin: Mounted::default(),
        }
    }
}

#[async_trait]
impl Client for Torrents {
    fn id(&self) -> &'static str {
        "qbittorrent-integration"
    }

    async fn begin(&self, server: &Server, run: &Path, downloads: &Path) {
        let session = self.qbt.sign_in().await;
        let into = json!({ "save_path": format!("{SHARED}/{}/{}", name_of(run), name_of(downloads)) });
        for (path, form) in [
            ("torrents/delete", "hashes=all&deleteFiles=false".to_owned()),
            ("app/setPreferences", format!("json={}", form_encode(&into.to_string()))),
        ] {
            let r = self.qbt.form(Some(&session), path, form).await;
            assert!(r.status().is_success(), "{path}: {}", r.status());
        }
        let (url, password) = (&self.qbt.container.base_url, &self.qbt.password);
        let settings = json!({ "url": url, "username": "admin", "password": password });
        self.plugin.mount(server, "qbittorrent-integration", settings).await;
    }

    fn mappings(&self, root: &Path) -> Value {
        json!([{ "client": self.id(), "remote": SHARED, "local": root }])
    }

    async fn offer(&self, path: &Path) -> Release {
        let run = path.ancestors().find(|a| a.ends_with(OFFERED)).and_then(Path::parent).expect("offered in a run");
        let at = format!("http://{}/{}", self.seed.bridge_ip(), name_of(run));
        let made = torrent(path, &format!("{at}/{OFFERED}/"));
        let file = format!("{}.torrent", made.hash);
        std::fs::create_dir_all(run.join(TORRENTS)).unwrap();
        std::fs::write(run.join(TORRENTS).join(&file), made.bytes).unwrap();
        let named = if path.is_dir() { path.file_name() } else { path.file_stem() };
        Release {
            title: named.unwrap().to_string_lossy().into_owned(),
            protocol: protocol::TORRENT.into(),
            size_bytes: 1,
            download_url: Some(format!("{at}/{TORRENTS}/{file}")),
            ..Default::default()
        }
    }
}

/// Jellyfin, a run's library its own: of films, or of series.
pub struct Films {
    jellyfin: BootstrappedMediaServer,
    series: bool,
    plugin: Mounted,
}

/// What a server has of a file: where, what it takes it for, and whether it
/// could read it.
#[derive(Debug)]
struct Held {
    at: String,
    title: String,
    /// A film's.
    year: Option<i64>,
    read: bool,
}

/// Where a container sees `at`, in a run's folder.
fn shared(run: &Path, at: &Path) -> String {
    let within = at.strip_prefix(run).unwrap().to_string_lossy().replace('\\', "/");
    format!("{SHARED}/{}/{within}", name_of(run))
}

/// A server's library, as a run holds it to what's on disk.
#[async_trait]
trait Shelf: Sync {
    const NAME: &'static str;

    /// Has it look at its library again.
    async fn look(&self);

    /// Each file it has, every version of a title one.
    async fn has(&self) -> Vec<Held>;

    /// Whether it takes a file for the title it is.
    fn titled(&self, held: &Held) -> bool;

    /// Holds what it has to the `files` of `library`, asking it to look
    /// again until it's so: each read, under its title, and nothing else.
    async fn agrees(&self, library: &Path, files: &[PathBuf]) -> Result<(), String> {
        let run = library.parent().unwrap();
        let there: BTreeSet<String> = files.iter().map(|f| shared(run, f)).collect();
        let right = |held: &Vec<Held>| {
            let one_of = |h: &Held| h.read && there.contains(&h.at) && self.titled(h);
            held.len() == there.len() && held.iter().all(one_of)
        };
        let looked = || async {
            self.look().await;
            // short: it's told to look again after
            eventually_within(Duration::from_secs(5), Duration::from_millis(300), || self.has(), right).await
        };
        let held = eventually_within(Duration::from_secs(60), Duration::ZERO, looked, right).await;
        if right(&held) { Ok(()) } else { Err(format!("{} has {held:#?}\nof {there:#?}", Self::NAME)) }
    }
}

impl Films {
    /// Seeing the runs' folders in `root`; of `series`, or of films.
    pub async fn boot(root: &Path, series: bool) -> Self {
        let jellyfin = bootstrap_jellyfin_sharing("long-run", Some(root)).await;
        Self { jellyfin, series, plugin: Mounted::default() }
    }

    async fn ask(&self, method: Method, path: &str, body: Option<Value>) -> Value {
        let asked = reqwest::Client::new()
            .request(method, format!("{}{path}", self.jellyfin.container.base_url))
            .header("Authorization", format!(r#"MediaBrowser Token="{}""#, self.jellyfin.api_key));
        answered(asked, path, body).await
    }
}

#[async_trait]
impl Shelf for Films {
    const NAME: &'static str = "Jellyfin";

    async fn look(&self) {
        self.ask(Method::POST, "/Library/Refresh", None).await;
    }

    async fn has(&self) -> Vec<Held> {
        let kinds = "Movie,Episode,Video";
        let path = format!("/Items?Recursive=true&IncludeItemTypes={kinds}&Fields=Path,MediaSources,ProductionYear");
        let all = self.ask(Method::GET, &path, None).await;
        let mut has = vec![];
        for item in all["Items"].as_array().into_iter().flatten() {
            let title = if self.series { &item["SeriesName"] } else { &item["Name"] };
            for source in item["MediaSources"].as_array().into_iter().flatten() {
                let streams = source["MediaStreams"].as_array();
                has.push(Held {
                    at: source["Path"].as_str().unwrap_or_default().to_owned(),
                    title: title.as_str().unwrap_or_default().to_owned(),
                    year: item["ProductionYear"].as_i64().filter(|_| !self.series),
                    read: streams.is_some_and(|all| all.iter().any(|s| s["Type"] == "Video")),
                });
            }
        }
        has
    }

    /// Whether it's taken for the title its folder says, `Title (Year)`, or
    /// an episode's season's folder; any, in one a person made that doesn't
    /// say.
    fn titled(&self, p: &Held) -> bool {
        let says = |folder: &str| {
            let (title, year) = folder.strip_suffix(')')?.rsplit_once(" (")?;
            Some((title.to_owned(), year.parse::<i64>().ok()?))
        };
        let folders = p.at.split('/').rev().skip(1).take(if self.series { 2 } else { 1 });
        folders.filter_map(says).next().is_none_or(|(title, year)| {
            // A file not named as its folder is, it calls by the folder's name.
            [title.clone(), format!("{title} ({year})")].contains(&p.title) && p.year.is_none_or(|y| y == year)
        })
    }
}

#[async_trait]
impl Reader for Films {
    async fn begin(&self, server: &Server, run: &Path, library: &Path) {
        let folders = self.ask(Method::GET, "/Library/VirtualFolders", None).await;
        for old in folders.as_array().into_iter().flatten().filter_map(|f| f["Name"].as_str()) {
            self.ask(Method::DELETE, &format!("/Library/VirtualFolders?name={old}&refreshLibrary=false"), None).await;
        }
        let root = format!("{SHARED}/{}", name_of(run));
        let kind = if self.series { "tvshows" } else { "movies" };
        let add = format!(
            "/Library/VirtualFolders?name={}&collectionType={kind}&paths={root}/{}&refreshLibrary=false",
            name_of(run),
            name_of(library)
        );
        // The titles are made up: nothing is looked up about them.
        let offline = |of: &str| json!({ "Type": of, "MetadataFetchers": [], "ImageFetchers": [] });
        let types = ["Movie", "Series", "Season", "Episode"].map(offline);
        let options = json!({ "EnableInternetProviders": false, "EnableRealtimeMonitor": false, "TypeOptions": types });
        self.ask(Method::POST, &add, Some(json!({ "LibraryOptions": options }))).await;
        let (url, key) = (&self.jellyfin.container.base_url, &self.jellyfin.api_key);
        let settings = json!({ "url": url, "apiKey": key, "mediaRoot": root });
        self.plugin.mount(server, "jellyfin-integration", settings).await;
    }

    async fn reads(&self, library: &Path, files: &[PathBuf]) -> Result<(), String> {
        self.agrees(library, files).await
    }
}

/// Komga, a run's library its own.
pub struct Komga {
    container: DockerContainer,
    plugin: Mounted,
}

impl Komga {
    /// Seeing the runs' folders in `root`.
    pub async fn boot(root: &Path) -> Self {
        Self { container: komga_seeing(root, None).await, plugin: Mounted::default() }
    }

    async fn ask(&self, method: Method, path: &str, body: Option<Value>) -> Value {
        let (user, password) = KOMGA_LOGIN;
        let asked = reqwest::Client::new().request(method, format!("{}/api/v1/{path}", self.container.base_url));
        answered(asked.basic_auth(user, Some(password)), path, body).await
    }

    /// The ids of its libraries: a run's alone, once it began.
    async fn libraries(&self) -> Vec<String> {
        let all = self.ask(Method::GET, "libraries", None).await;
        all.as_array().into_iter().flatten().filter_map(|l| l["id"].as_str().map(str::to_owned)).collect()
    }
}

#[async_trait]
impl Shelf for Komga {
    const NAME: &'static str = "Komga";

    async fn look(&self) {
        for id in self.libraries().await {
            self.ask(Method::POST, &format!("libraries/{id}/scan"), None).await;
        }
    }

    async fn has(&self) -> Vec<Held> {
        let all = self.ask(Method::GET, "books?size=500", None).await;
        let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
        let held = |b: &Value| Held {
            at: text(&b["url"]),
            title: text(&b["seriesTitle"]),
            year: None,
            read: b["media"]["status"] == "READY" && b["media"]["pagesCount"].as_u64() > Some(0),
        };
        // One gone from disk is kept, and said to be, until its trash is
        // emptied.
        all["content"].as_array().into_iter().flatten().filter(|b| b["deleted"] != true).map(held).collect()
    }

    /// A series is the folder its books are in.
    fn titled(&self, held: &Held) -> bool {
        held.at.rsplit('/').nth(1) == Some(held.title.as_str())
    }
}

#[async_trait]
impl Reader for Komga {
    async fn begin(&self, server: &Server, run: &Path, library: &Path) {
        for old in self.libraries().await {
            self.ask(Method::DELETE, &format!("libraries/{old}"), None).await;
        }
        let library = json!({ "name": name_of(run), "root": shared(run, library) });
        self.ask(Method::POST, "libraries", Some(library)).await;
        let ((user, password), root) = (KOMGA_LOGIN, format!("{SHARED}/{}", name_of(run)));
        let set_to =
            json!({ "url": self.container.base_url, "username": user, "password": password, "mediaRoot": root });
        self.plugin.mount(server, "komga-integration", set_to).await;
    }

    async fn reads(&self, library: &Path, files: &[PathBuf]) -> Result<(), String> {
        self.agrees(library, files).await
    }
}
