//! A server with a plugin of films on it, one that says what was asked
//! for, and a device's server following it: what the tests of what a
//! device keeps offline start from. Two real servers.

use std::{
    collections::BTreeMap,
    path::Path,
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use async_trait::async_trait;
use axum::response::IntoResponse as _;
use palantarr_sdk::{
    AssetRole, AssetsResponse, CalendarEntry, CalendarQuery, Field, ImageSize, Item, LibraryQuery, Manifest,
    MediaAsset, MediaType, OfferedCapability,
    runtime::{AssetBytes, ImageResponse, Plugin, PluginError},
    service,
};
use palantarr_server::{
    api::{self, AppState},
    file_sets::FileSets,
    follow::Follow,
    offline,
    registry::Registry,
};
use palantarr_store::Store;
use reqwest::StatusCode;
use serde_json::{Value, json};
use tokio::sync::Semaphore;

use super::{LOGIN_SECRET, Server, spawn};

pub const FILM: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
/// A full-size poster: a real picture, so it can be scaled.
pub static POSTER: LazyLock<Vec<u8>> = LazyLock::new(|| {
    let picture = image::RgbImage::from_fn(1000, 1500, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, 90]));
    let mut png = std::io::Cursor::new(vec![]);
    picture.write_to(&mut png, image::ImageFormat::Png).unwrap();
    png.into_inner()
});

/// A film the followed server lists: held there or not, its tags, and its
/// files with their bytes.
#[derive(Clone)]
pub struct Film {
    pub id: String,
    pub title: String,
    pub available: bool,
    pub tags: Vec<String>,
    pub ids: BTreeMap<String, String>,
    pub files: Vec<(MediaAsset, Vec<u8>)>,
}

impl Film {
    /// One of one file, [`FILM`], its version not said; without art.
    pub fn new(id: &str, title: &str) -> Film {
        let named = MediaAsset::new(format!("file:{id}"), AssetRole::Primary, "../A Film.mkv", "video/x-matroska");
        let file = MediaAsset { size_bytes: Some(FILM.len() as u64), ..named };
        Film {
            id: id.into(),
            title: title.into(),
            available: true,
            tags: vec![],
            ids: BTreeMap::new(),
            files: vec![(file, FILM.to_vec())],
        }
    }

    pub fn tagged(self, tag: &str) -> Film {
        Film { tags: vec![tag.into()], ..self }
    }

    fn item(&self) -> Item {
        Item {
            id: self.id.clone(),
            media_type: "film".into(),
            title: self.title.clone(),
            available: self.available,
            image: Some(format!("plugin-image:poster/{}", self.id)),
            external_ids: self.ids.clone(),
            asset_types: self.files.iter().map(|(a, _)| a.content_type.clone()).collect(),
            fields: [(palantarr_sdk::TAG.to_owned(), json!(self.tags))].into(),
            ..Default::default()
        }
    }
}

/// A part's type and bytes.
pub type Part = (String, Vec<u8>);

/// The followed server's films ([`Film`]); and one upcoming, held there
/// once `held` says so.
#[derive(Clone)]
pub struct Vault {
    pub held: Arc<AtomicBool>,
    pub films: Arc<Mutex<Vec<Film>>>,
    /// Each file asked for, by its asset's id.
    pub fetched: Arc<Mutex<Vec<String>>>,
    /// The parts of what's converted as it plays, by `<asset>/<part>`.
    pub parts: Arc<Mutex<BTreeMap<String, Part>>>,
    /// A file is served once there's a permit: closed, none is.
    pub gate: Arc<Semaphore>,
}

impl Default for Vault {
    /// Two films, both held there.
    fn default() -> Self {
        Vault::of(vec![Film::new("1", "Kept Film"), Film::new("2", "Unkept Film")])
    }
}

impl Vault {
    pub fn of(films: Vec<Film>) -> Vault {
        Vault {
            held: Arc::default(),
            films: Arc::new(Mutex::new(films)),
            fetched: Arc::default(),
            parts: Arc::default(),
            gate: Arc::new(Semaphore::new(Semaphore::MAX_PERMITS)),
        }
    }

    /// Changes film `id` there.
    pub fn change(&self, id: &str, change: impl FnOnce(&mut Film)) {
        change(self.films.lock().unwrap().iter_mut().find(|f| f.id == id).unwrap());
    }

    /// The bytes of film `id`'s one file from now, and what version it is.
    pub fn replace(&self, id: &str, bytes: &[u8], version: &str) {
        self.change(id, |f| {
            let asset = &mut f.files[0].0;
            (asset.size_bytes, asset.version) = (Some(bytes.len() as u64), Some(version.to_owned()));
            f.files[0].1 = bytes.to_vec();
        });
    }

    fn film(&self, id: &str) -> Option<Film> {
        self.films.lock().unwrap().iter().find(|f| f.id == id).cloned()
    }
}

#[async_trait]
impl Plugin for Vault {
    fn manifest(&self) -> Manifest {
        Manifest {
            media_types: vec![MediaType::new("film", "Films").field(Field::tag()).browsed_by(palantarr_sdk::TAG)],
            // Asked each time: a test changes what's there.
            offers: [service::LIBRARY, service::LOOKUP, service::ASSETS, service::CALENDAR]
                .map(|service| OfferedCapability { cache_secs: Some(0), ..OfferedCapability::new(service) })
                .into(),
            ..Manifest::new("vault", "Vault", "1")
        }
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(self.films.lock().unwrap().iter().map(Film::item).collect())
    }

    async fn calendar(&self, _: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let tomorrow = chrono::Utc::now().date_naive() + chrono::Days::new(1);
        Ok(vec![CalendarEntry {
            id: "3".into(),
            media_type: "film".into(),
            title: "Upcoming Film".into(),
            label: "In cinemas".into(),
            available: self.held.load(Ordering::SeqCst),
            image: Some("plugin-image:poster/3".into()),
            ..CalendarEntry::all_day(tomorrow)
        }])
    }

    async fn item(&self, _: &str, id: &str) -> Result<Option<Item>, PluginError> {
        Ok(self.film(id).map(|f| f.item()))
    }

    async fn assets(&self, _: &str, item_id: &str) -> Result<AssetsResponse, PluginError> {
        let film = self.film(item_id).ok_or_else(|| PluginError::BadRequest(format!("no film {item_id}")))?;
        Ok(AssetsResponse { assets: film.files.into_iter().map(|(asset, _)| asset).collect() })
    }

    async fn asset(&self, id: &str, _: Option<&str>) -> Result<AssetBytes, PluginError> {
        drop(self.gate.acquire().await.map_err(PluginError::upstream)?);
        self.fetched.lock().unwrap().push(id.to_owned());
        if let Some((content_type, bytes)) = self.parts.lock().unwrap().get(id).cloned() {
            return Ok(AssetBytes::new(content_type, bytes));
        }
        let films = self.films.lock().unwrap();
        let (asset, bytes) = films.iter().flat_map(|f| &f.files).find(|(a, _)| a.id == id).cloned().unwrap();
        Ok(AssetBytes::new(asset.content_type, bytes))
    }

    async fn image(&self, _: &str, _: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        Ok(Some(ImageResponse::new("image/png", POSTER.clone())))
    }
}

/// Says the user asked for these of the vault's films.
#[derive(Clone, Default)]
pub struct Asked(pub Arc<Mutex<Vec<String>>>);

#[async_trait]
impl Plugin for Asked {
    fn manifest(&self) -> Manifest {
        Manifest { offers: vec![OfferedCapability::new(service::REQUESTED)], ..Manifest::new("asked", "Asked", "1") }
    }

    async fn handle_capability(&self, capability: &str, _: Value) -> Result<Value, PluginError> {
        assert_eq!(capability, service::REQUESTED);
        let films = self.0.lock().unwrap();
        Ok(films.iter().map(|id| json!({ "plugin": "vault", "media_type": "film", "item_id": id })).collect())
    }
}

/// The server followed, on a UI port that can be stopped, and served again.
pub struct Followed {
    pub ui: String,
    /// Both its ports, to register more on.
    pub server: Server,
    pub vault: Vault,
    pub asked: Asked,
    /// A call whose path ends with this fails there.
    pub fails: Arc<Mutex<Option<String>>>,
    state: AppState,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    served: Option<tokio::task::JoinHandle<()>>,
}

impl Followed {
    pub async fn start() -> Followed {
        Followed::with(Vault::default()).await
    }

    pub async fn with(vault: Vault) -> Followed {
        Followed::behind(vault, false).await
    }

    /// One behind a login, or not.
    pub async fn behind(vault: Vault, login: bool) -> Followed {
        Followed::serving(vault, login, FileSets::default()).await
    }

    /// One keeping its plugins' file sets.
    pub async fn with_files(vault: Vault, files: FileSets) -> Followed {
        Followed::serving(vault, false, files).await
    }

    async fn serving(vault: Vault, login: bool, files: FileSets) -> Followed {
        let state = AppState::new(Registry::new(), Store::in_memory().await.unwrap(), None, login)
            .with_login_secret(LOGIN_SECRET)
            .with_file_sets(files);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ui = format!("http://{}", listener.local_addr().unwrap());
        let server = Server { ui: ui.clone(), plugins: spawn(api::plugin_router(state.clone())).await };
        let (asked, fails) = (Asked::default(), Arc::default());
        let mut followed =
            Followed { ui, server, vault: vault.clone(), asked: asked.clone(), fails, state, stop: None, served: None };
        followed.serve(listener);
        assert!(followed.server.register(vault, None).await.status().is_success());
        assert!(followed.server.register(asked, None).await.status().is_success());
        followed
    }

    fn serve(&mut self, listener: tokio::net::TcpListener) {
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let fails = self.fails.clone();
        let app = api::router(self.state.clone()).layer(axum::middleware::from_fn(
            move |req: axum::extract::Request, next: axum::middleware::Next| {
                let broken = fails.lock().unwrap().as_ref().is_some_and(|end| req.uri().path().ends_with(end));
                async move {
                    match broken {
                        true => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
                        false => next.run(req).await,
                    }
                }
            },
        ));
        let app = palantarr_server::testing::behind_login(app);
        let served = tokio::spawn(async move {
            axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let _ = stopped.await;
                })
                .await
                .unwrap();
        });
        (self.stop, self.served) = (Some(stop), Some(served));
    }

    /// Unreachable from now.
    pub async fn stop(&mut self) {
        self.stop.take().unwrap().send(()).unwrap();
        self.served.take().unwrap().await.unwrap();
    }

    /// Reached again, at the same address.
    pub async fn back(&mut self) {
        let addr = self.ui.strip_prefix("http://").unwrap().to_owned();
        self.serve(tokio::net::TcpListener::bind(addr).await.unwrap());
    }
}

/// A device's server following `server`, its copy kept in `dir`.
pub async fn device(server: &str, dir: &Path) -> (String, AppState) {
    let follow = Follow::new(server, "default").keeping_in(dir, offline::ART_CACHE_DEFAULT).unwrap();
    let state = AppState::new(Registry::new(), Store::in_memory().await.unwrap(), None, false).following(follow);
    (Server::serve(state.clone()).await.ui, state)
}

/// A server behind a login with the vault, and a device of bo's following
/// it, bo in a group that may browse, keep settings and `permission`.
pub async fn device_of_one_who_may(permission: &str, dir: &Path) -> (String, AppState) {
    let server = Server::start(None, true).await;
    assert!(server.register(Vault::default(), None).await.status().is_success());
    let http = palantarr_sdk::testing::client();
    let as_ada = |r: reqwest::RequestBuilder| r.header("x-auth-request-email", "ada@example.com").send();
    let group = json!({ "label": "Only", "permissions": ["browse", "own_settings", permission] });
    let made = as_ada(http.post(format!("{}/api/v1/groups", server.ui)).json(&group)).await.unwrap();
    assert_eq!(made.status(), StatusCode::CREATED);
    let made: Value = made.json().await.unwrap();
    let bo = http.get(format!("{}/api/v1/me", server.ui)).header("x-auth-request-email", "bo@example.com");
    assert!(bo.send().await.unwrap().status().is_success());
    let to = json!({ "group": made["id"] });
    let put = as_ada(http.put(format!("{}/api/v1/users/bo@example.com", server.ui)).json(&to)).await.unwrap();
    assert_eq!(put.status(), StatusCode::OK);

    let follow = Follow::new(&server.ui, "default")
        .passing_on("x-auth-request-email", "bo@example.com")
        .unwrap()
        .keeping_in(dir, offline::ART_CACHE_DEFAULT)
        .unwrap();
    let state = AppState::new(Registry::new(), Store::in_memory().await.unwrap(), None, false).following(follow);
    assert_eq!(palantarr_server::follow::pass(&state).await.error, None);
    (Server::serve(state.clone()).await.ui, state)
}

pub async fn get(url: &str) -> Value {
    let r = palantarr_sdk::testing::client().get(url).send().await.unwrap();
    assert!(r.status().is_success(), "{url}: {}", r.status());
    r.json().await.unwrap()
}

/// What `device` says of item `id` it keeps, or is keeping.
pub async fn kept(device: &str, id: &str) -> Option<Value> {
    let list = get(&format!("{device}/api/v1/kept")).await;
    list["items"].as_array().unwrap().iter().find(|k| k["item_id"] == id).cloned()
}

/// Keeps item `id` offline and waits until it's kept: its line in the list.
pub async fn keep(device: &str, id: &str) -> Value {
    let r = palantarr_sdk::testing::client().put(format!("{device}/api/v1/kept/vault/film/{id}")).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::ACCEPTED, "{}", r.text().await.unwrap());
    until(&format!("{id} kept"), async || {
        let line = kept(device, id).await?;
        assert!(line["progress"]["error"].is_null(), "{line}");
        (line["kept_at"].is_string() && line["progress"].is_null()).then_some(line)
    })
    .await
}

/// What `found` finds, asked until it does: `what` it waits for.
pub async fn until<T>(what: &str, found: impl AsyncFn() -> Option<T>) -> T {
    palantarr_sdk::testing::eventually(|| found(), Option::is_some).await.unwrap_or_else(|| panic!("never: {what}"))
}

/// The bytes of film `id`'s file as `device` serves them to a download.
pub async fn file(device: &str, id: &str) -> Vec<u8> {
    let r = palantarr_sdk::testing::client()
        .get(format!("{device}/api/v1/downloads/vault/film/{id}/file/file%3A{id}"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK, "film {id}'s file");
    r.bytes().await.unwrap().to_vec()
}
