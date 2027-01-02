//! What this device is (desktop and Android): the server, the embedded one
//! ([`crate::embedded`]), or a client of a server elsewhere. Nothing starts
//! until it's chosen: the app's page asks on first start, and the choice is
//! kept in the data folder ([`FILE`]), changeable from Settings. A client
//! starts no embedded server, unless it keeps a copy of its server here:
//! then the embedded server follows it, and the page talks to that.
//!
//! The page asks over HTTP, never a Tauri command, so every shell behaves
//! the same: an endpoint on loopback the app serves from launch, told only
//! to the app's own pages, with a token made at launch
//! (`__PALANTARR_SHELL__.device`). The token keeps out any other page on
//! this machine, which can reach loopback too.
//!
//! What's at an address someone gave is looked at there (`POST
//! /v1/device/probe`, [`crate::probe`]), and a server behind a login is
//! signed in to (`POST /v1/device/login`, [`crate::sign_in`]) before a copy
//! of it is kept. A server that didn't start is started again (`POST
//! /v1/device/start`), from no data if another version made what's there
//! (`POST /v1/device/begin-again`).

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use palantarr_server::{
    certificates::{self, Trust},
    follow::Follow,
    start::{self, StartError},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    embedded::{self, Embedded},
    probe::{Home, probe},
    sign_in::SignIn,
    suits::Suggests,
    window_trust::WindowTrust,
};

/// Where the choice is kept, in the data folder.
pub const FILE: &str = "device.json";
/// The header the app's page sends its token in.
const TOKEN_HEADER: &str = "x-palantarr-device-token";

/// This device: the server, or a client of `server`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "lowercase")]
pub enum Choice {
    Server,
    Client {
        server: String,
        /// A copy kept on this device: its own server follows the one
        /// connected to, and the page talks to it, so it works offline.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        keep_copy: bool,
        /// The server's frontend it opens there: an invite's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<String>,
        /// What the user said of its certificates.
        #[serde(default, skip_serializing_if = "Trust::is_none")]
        trust: Trust,
    },
}

impl Choice {
    /// The choice, a client's server by its [`address`].
    fn checked(self) -> Result<Choice, String> {
        let Choice::Client { server, keep_copy, profile, trust } = self else { return Ok(self) };
        if let Some(profile) = profile.as_deref().filter(|p| !palantarr_sdk::is_valid_frontend_slug(p)) {
            return Err(format!("{profile:?} names no frontend"));
        }
        trust.rule()?;
        Ok(Choice::Client { server: address(&server)?, keep_copy, profile, trust })
    }
}

/// A server's address as an `http(s)` origin and path, with no trailing
/// slash; anything else refused.
fn address(server: &str) -> Result<String, String> {
    let url = reqwest::Url::parse(server.trim()).map_err(|e| format!("not a web address: {e}"))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err("not a web address: it needs http:// or https:// and a host".into());
    }
    Ok(format!("{}{}", url.origin().ascii_serialization(), url.path().trim_end_matches('/')))
}

/// Starts the embedded server with its data in a folder, following a
/// server when it keeps a copy of one.
pub type Starter = Box<dyn Fn(&Path, Option<Follow>) -> Result<Embedded, StartError> + Send + Sync>;

/// Told the instance's name when this device starts serving as the
/// server, and `None` when it stops (Android's foreground service).
pub type Watcher = Box<dyn Fn(Option<&str>) + Send + Sync>;

/// The choice, and the embedded server when it's the server.
pub struct Device {
    dir: Result<PathBuf, String>,
    choice: Option<Choice>,
    embedded: Option<Embedded>,
    /// The frontend the embedded server was started to open.
    opening: Option<String>,
    /// What it was started to take of its server's certificates.
    trusted: Trust,
    problem: Option<String>,
    /// Whether that is another version's data, which can be begun again from.
    old_data: bool,
    /// The user's login at the server a copy is kept of.
    sign_in: Arc<SignIn>,
    /// What the app's window takes of the server's certificates.
    window: WindowTrust,
    start: Starter,
    watcher: Watcher,
    /// What the watcher was told last.
    said: Option<String>,
}

impl Device {
    /// The device as last chosen in `dir` (none on first start), its server
    /// started if it's the server. A choice that can't be read is said, and
    /// asked again. `watcher` is told when it serves (see [`Watcher`]).
    pub fn open(dir: Result<PathBuf, String>, start: Starter, watcher: Watcher) -> Device {
        let (choice, problem) = match dir.as_deref().map_err(Clone::clone).and_then(kept) {
            Ok(choice) => (choice, None),
            Err(e) => {
                tracing::error!(error = %e, "what this device is isn't known: asked again");
                (None, Some(e))
            }
        };
        let sign_in = Arc::new(SignIn::open(dir.clone()));
        let mut device = Device {
            dir,
            choice,
            embedded: None,
            opening: None,
            trusted: Trust::default(),
            problem,
            old_data: false,
            sign_in,
            window: WindowTrust::default(),
            start,
            watcher,
            said: None,
        };
        let _ = device.act();
        device
    }

    /// The user's logins, for a test to change.
    #[cfg(test)]
    pub fn sign_in(&self) -> Arc<SignIn> {
        self.sign_in.clone()
    }

    /// The instance's name, when this device is its server.
    pub fn app_name(&self) -> Option<String> {
        self.embedded.as_ref().map(|e| e.app_name.clone())
    }

    /// Keeps `choice` and acts on it (see [`Device::act`]); of the logins,
    /// only the one at the server a copy is kept of stays.
    pub fn choose(&mut self, choice: Choice) -> Result<(), String> {
        let dir = self.dir.as_deref().map_err(|e| format!("the choice can't be kept: {e}"))?;
        keep(dir, &choice)?;
        self.sign_in.keep_only(match &choice {
            Choice::Client { server, keep_copy: true, .. } => Some(server),
            _ => None,
        })?;
        self.problem = None;
        self.choice = Some(choice);
        self.act()
    }

    /// Acts on the choice again, after its server didn't start; what came of
    /// it is the view's `problem`.
    fn again(&mut self) {
        if let Err(e) = self.act() {
            tracing::warn!(error = %e, "tried again, to no avail");
        }
    }

    /// Moves another version's data aside, whole, and starts with none;
    /// where it went. Refused unless that's why the server didn't start.
    fn begin_again(&mut self) -> Result<PathBuf, String> {
        if !self.old_data {
            return Err("nothing here needs beginning again from".into());
        }
        let dir = self.dir.as_deref().map_err(Clone::clone)?;
        let aside = start::set_aside(dir).map_err(|e| e.to_string())?;
        tracing::warn!(aside = %aside.display(), "another version's data moved aside, to begin again");
        self.old_data = false;
        self.again();
        Ok(aside)
    }

    /// Stops the embedded server, if it's running.
    pub fn stop(&mut self) {
        if let Some(server) = self.embedded.take() {
            server.stop();
        }
        self.tell();
    }

    /// Acts on the choice: the embedded server started for the server, or
    /// following the server connected to for a copy kept here (started
    /// again, after a failure, or for another server); stopped for a
    /// client keeping no copy.
    fn act(&mut self) -> Result<(), String> {
        match &self.choice {
            Some(Choice::Client { server, trust, .. }) => self.window.follow(trust.rule()?, server),
            _ => self.window.follow(Trust::default().rule()?, ""),
        }
        let follows = match &self.choice {
            Some(Choice::Server) => None,
            Some(Choice::Client { server, keep_copy: true, profile, trust }) => {
                Some(((server.clone(), trust.clone()), profile.clone()))
            }
            Some(Choice::Client { keep_copy: false, .. }) | None => {
                self.stop();
                return Ok(());
            }
        };
        let (server, profile) = follows.unzip();
        self.start_server(server.as_ref().map(|(server, trust)| (server.as_str(), trust)), profile.flatten())
    }

    /// Starts the embedded server following `follows`, to open its frontend
    /// `profile`, its certificates taken as the user said, unless it's
    /// running so already; a failure is said to the page, and choosing again
    /// retries.
    fn start_server(&mut self, follows: Option<(&str, &Trust)>, profile: Option<String>) -> Result<(), String> {
        let (at, trust) = (follows.map(|f| f.0), follows.map(|f| f.1.clone()).unwrap_or_default());
        match &self.embedded {
            Some(running) if running.follows.as_deref() == at && self.opening == profile && self.trusted == trust => {
                return Ok(());
            }
            Some(_) => self.stop(),
            None => {}
        }
        let dir = self.dir.as_deref().map_err(Clone::clone)?;
        let follow = at.map(|server| {
            let follow = embedded::following(server).trusting(&trust)?;
            Ok::<_, String>(follow.signed_in_by(self.sign_in.at(server, &trust)).opening(profile.clone()))
        });
        match (self.start)(dir, follow.transpose()?) {
            Ok(server) => {
                self.embedded = Some(server);
                (self.opening, self.trusted) = (profile, trust);
                (self.problem, self.old_data) = (None, false);
                self.tell();
                Ok(())
            }
            Err(e) => {
                self.old_data = matches!(e, StartError::OtherVersion { .. });
                let e = format!("This device's server didn't start: {e}");
                tracing::error!(error = %e, "embedded server");
                self.problem = Some(e.clone());
                Err(e)
            }
        }
    }

    /// The instance's name while its server runs as this device's choice of
    /// server: not for a copy kept of another.
    fn serving(&self) -> Option<String> {
        match self.choice {
            Some(Choice::Server) => self.app_name(),
            _ => None,
        }
    }

    /// Tells the watcher whether it's serving, when that changed.
    fn tell(&mut self) {
        let serving = self.serving();
        if serving != self.said {
            (self.watcher)(serving.as_deref());
            self.said = serving;
        }
    }

    /// What the page is told: the choice, the embedded server's address,
    /// what can be chosen, what suits it, what went wrong, and how signing in goes.
    fn view(&self) -> Value {
        let (mode, server, keep_copy, profile, trust) = match &self.choice {
            None => (None, None, false, None, None),
            Some(Choice::Server) => (Some("server"), None, false, None, None),
            Some(Choice::Client { server, keep_copy, profile, trust }) => {
                (Some("client"), Some(server.as_str()), *keep_copy, profile.as_deref(), Some(trust))
            }
        };
        json!({
            "mode": mode,
            "server": server,
            "keep_copy": keep_copy,
            "profile": profile,
            "trust": trust,
            "local": self.embedded.as_ref().map(|e| e.url.as_str()),
            "offers": ["server", "client", "keep_copy"],
            "suggests": Suggests::here(),
            "problem": self.problem,
            "begins_again": self.old_data,
            "login": self.sign_in.view(),
        })
    }
}

/// The choice kept in `dir`, if any.
fn kept(dir: &Path) -> Result<Option<Choice>, String> {
    let path = dir.join(FILE);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("couldn't read {}: {e}", path.display())),
    };
    serde_json::from_str(&text).map(Some).map_err(|e| format!("couldn't read {}: {e}", path.display()))
}

/// Keeps `choice` in `dir`.
fn keep(dir: &Path, choice: &Choice) -> Result<(), String> {
    write_whole(dir, FILE, &serde_json::to_string(choice).map_err(|e| e.to_string())?)
}

/// Writes `text` as `file` in `dir`, whole or not at all.
pub(crate) fn write_whole(dir: &Path, file: &str, text: &str) -> Result<(), String> {
    let path = dir.join(file);
    let failed = |e: std::io::Error| format!("couldn't keep {}: {e}", path.display());
    std::fs::create_dir_all(dir).map_err(failed)?;
    let partial = dir.join(format!("{file}.partial"));
    std::fs::write(&partial, text).map_err(failed)?;
    std::fs::rename(&partial, &path).map_err(failed)
}

/// The endpoint, serving: its address and token, for the app's pages.
pub struct Endpoint {
    pub url: String,
    pub token: String,
    device: Shared,
}

impl Endpoint {
    /// The instance's name, when this device is its server: the window's
    /// title, on desktop.
    #[cfg(desktop)]
    pub fn app_name(&self) -> Option<String> {
        self.device.lock().ok().and_then(|d| d.app_name())
    }

    /// What the window takes of the server's certificates, as it changes.
    pub fn window(&self) -> Option<WindowTrust> {
        self.device.lock().ok().map(|d| d.window.clone())
    }

    /// Stops the embedded server, if it's running; the endpoint goes with
    /// the app.
    pub fn stop(&self) {
        match self.device.lock() {
            Ok(mut device) => device.stop(),
            Err(_) => tracing::error!("the device's state is poisoned: its server not stopped"),
        }
    }
}

type Shared = Arc<Mutex<Device>>;

/// Serves `device`'s endpoint on a loopback port, on the app's runtime;
/// `home` is asked before it looks for a server on the home network.
pub fn serve(device: Device, home: Home) -> Result<Endpoint, String> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).map_err(|e| format!("bind the device's port: {e}"))?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let url = format!("http://{}", listener.local_addr().map_err(|e| e.to_string())?);
    let token = token()?;
    let sign_in = device.sign_in.clone();
    let device = Arc::new(Mutex::new(device));
    let app = router(device.clone(), sign_in, token.clone(), home);
    tauri::async_runtime::spawn(async move {
        let served = match tokio::net::TcpListener::from_std(listener) {
            Ok(listener) => axum::serve(listener, app).await,
            Err(e) => Err(e),
        };
        if let Err(e) = served {
            tracing::error!(error = %e, "the device's endpoint stopped");
        }
    });
    Ok(Endpoint { url, token, device })
}

/// A token made at launch: 128 random bits, as hex.
fn token() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| format!("make the device's token: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// `GET` and `PUT /v1/device`, `POST /v1/device/start`, `.../begin-again`,
/// `.../login`, `.../probe` and `.../authority`, for the app's own origins (CORS) holding the token.
fn router(device: Shared, sign_in: Arc<SignIn>, token: String, home: Home) -> Router {
    Router::new()
        .route("/v1/device", get(read).put(choose))
        .route("/v1/device/start", post(start_again))
        .route("/v1/device/begin-again", post(begin_again))
        .route("/v1/device/login", post(login))
        .with_state((device, sign_in, Arc::<str>::from(token.as_str())))
        .route("/v1/device/probe", post(look))
        .with_state((home, Arc::<str>::from(token.as_str())))
        .route("/v1/device/authority", post(authority))
        .with_state(Arc::<str>::from(token))
        .layer(palantarr_server::api::cors())
}

type Ctx = (Shared, Arc<SignIn>, Arc<str>);

fn allowed(headers: &HeaderMap, token: &str) -> bool {
    headers.get(TOKEN_HEADER).is_some_and(|v| v.as_bytes() == token.as_bytes())
}

fn refused(status: StatusCode, error: &str) -> Response {
    (status, Json(json!({ "error": error }))).into_response()
}

async fn read(State((device, _, token)): State<Ctx>, headers: HeaderMap) -> Response {
    if !allowed(&headers, &token) {
        return refused(StatusCode::UNAUTHORIZED, "not the app's page");
    }
    with_device(device, |d| Ok(d.view())).await
}

async fn choose(State((device, _, token)): State<Ctx>, headers: HeaderMap, Json(choice): Json<Choice>) -> Response {
    if !allowed(&headers, &token) {
        return refused(StatusCode::UNAUTHORIZED, "not the app's page");
    }
    let choice = match choice.checked() {
        Ok(choice) => choice,
        Err(e) => return refused(StatusCode::BAD_REQUEST, &e),
    };
    // Starting or stopping the server blocks while it's ready or drained.
    with_device(device, move |d| d.choose(choice).map(|()| d.view())).await
}

/// Starts the device's server again, after it didn't: the view says how it
/// went.
async fn start_again(State((device, _, token)): State<Ctx>, headers: HeaderMap) -> Response {
    if !allowed(&headers, &token) {
        return refused(StatusCode::UNAUTHORIZED, "not the app's page");
    }
    with_device(device, |d| {
        d.again();
        Ok(d.view())
    })
    .await
}

/// Begins again (see [`Device::begin_again`]): the view, with where the old
/// data is in `set_aside`.
async fn begin_again(State((device, _, token)): State<Ctx>, headers: HeaderMap) -> Response {
    if !allowed(&headers, &token) {
        return refused(StatusCode::UNAUTHORIZED, "not the app's page");
    }
    with_device(device, |d| {
        let aside = d.begin_again()?;
        let mut view = d.view();
        view["set_aside"] = json!(aside.display().to_string());
        Ok(view)
    })
    .await
}

/// The server to sign in to, or look for.
#[derive(Deserialize)]
struct ServerAt {
    server: String,
    /// What the user said of its certificates.
    #[serde(default)]
    trust: Trust,
}

/// A file that may be an authority's certificate, in base64.
#[derive(Deserialize)]
struct Given {
    file: String,
}

/// The authority whose certificate a file holds: its `name`, `issuer`,
/// `expires` and `sha256`, to be shown, and its `pem`, to be trusted.
async fn authority(State(token): State<Arc<str>>, headers: HeaderMap, Json(given): Json<Given>) -> Response {
    if !allowed(&headers, &token) {
        return refused(StatusCode::UNAUTHORIZED, "not the app's page");
    }
    let file = STANDARD.decode(&given.file).map_err(|e| format!("the file didn't arrive whole: {e}"));
    match file.and_then(|file| certificates::read_authority(&file)) {
        Ok((pem, shown)) => {
            let mut said = json!(shown);
            said["pem"] = json!(pem);
            Json(said).into_response()
        }
        Err(e) => refused(StatusCode::BAD_REQUEST, &e),
    }
}

/// Starts signing in to a server (see [`SignIn::begin`]): what to show is
/// the view's `login`, read again until it's done.
async fn login(State((device, sign_in, token)): State<Ctx>, headers: HeaderMap, Json(at): Json<ServerAt>) -> Response {
    if !allowed(&headers, &token) {
        return refused(StatusCode::UNAUTHORIZED, "not the app's page");
    }
    let server = match address(&at.server) {
        Ok(server) => server,
        Err(e) => return refused(StatusCode::BAD_REQUEST, &e),
    };
    if let Err(e) = sign_in.begin(&server, &at.trust).await {
        tracing::warn!(%server, error = %e, "signing in to a server didn't start");
        return refused(StatusCode::BAD_GATEWAY, &e);
    }
    with_device(device, |d| Ok(d.view())).await
}

/// What answers at an address (see [`probe`]).
async fn look(State((home, token)): State<(Home, Arc<str>)>, headers: HeaderMap, Json(at): Json<ServerAt>) -> Response {
    if !allowed(&headers, &token) {
        return refused(StatusCode::UNAUTHORIZED, "not the app's page");
    }
    match address(&at.server) {
        Ok(server) => Json(probe(&server, &at.trust, &home).await).into_response(),
        Err(e) => refused(StatusCode::BAD_REQUEST, &e),
    }
}

/// Runs `f` on the device off the runtime: starting and stopping its
/// server block.
async fn with_device(
    device: Shared,
    f: impl FnOnce(&mut Device) -> Result<Value, String> + Send + 'static,
) -> Response {
    let done = tokio::task::spawn_blocking(move || {
        let mut device = device.lock().map_err(|_| "the device's state is poisoned".to_owned())?;
        f(&mut device)
    })
    .await;
    match done {
        Ok(Ok(view)) => Json(view).into_response(),
        Ok(Err(e)) => {
            tracing::error!(error = %e, "the device's choice failed");
            refused(StatusCode::INTERNAL_SERVER_ERROR, &e)
        }
        Err(e) => refused(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use palantarr_sdk::testing::{TempDir, env};
    use palantarr_server::{certificates::testing::Authority, start};

    use super::*;

    /// A starter of real embedded servers (no default plugins) recording
    /// whom each followed.
    pub(crate) fn recording() -> (Starter, Arc<Mutex<Vec<Option<String>>>>) {
        let started = Arc::new(Mutex::new(vec![]));
        let record = started.clone();
        let start: Starter = Box::new(move |dir: &Path, follows: Option<Follow>| {
            record.lock().unwrap().push(follows.as_ref().map(|f| f.server.clone()));
            let given = env(&[("PALANTARR_DEFAULT_PLUGINS", String::new())]);
            let from_env = start::from_env(crate::embedded::with_defaults(given, dir, follows.is_some()))?;
            crate::embedded::spawn(from_env, follows, crate::embedded::Lent::default())
        });
        (start, started)
    }

    /// A watcher of nothing.
    pub(crate) fn unwatched() -> Watcher {
        Box::new(|_| {})
    }

    /// A watcher recording what it was told.
    fn watching() -> (Watcher, Arc<Mutex<Vec<Option<String>>>>) {
        let said = Arc::new(Mutex::new(vec![]));
        let record = said.clone();
        (Box::new(move |serving: Option<&str>| record.lock().unwrap().push(serving.map(str::to_owned))), said)
    }

    /// Android keeps a foreground service while this device is the server:
    /// the device says when its server starts serving as that, and when it
    /// stops, once each. A copy kept of another server isn't serving.
    #[tokio::test]
    async fn it_says_when_it_starts_and_stops_serving() {
        let tmp = TempDir::new("device-serving");
        let dir = tmp.path().join("data");
        let copy = Choice::Client {
            server: "http://palantarr.example".into(),
            keep_copy: true,
            profile: None,
            trust: Trust::default(),
        };
        let (start, _) = recording();
        let (watcher, said) = watching();
        let mut device = Device::open(Ok(dir.clone()), start, watcher);
        assert!(said.lock().unwrap().is_empty(), "nothing chosen, nothing said");

        device.choose(Choice::Server).unwrap();
        let name = device.app_name().expect("the server's name");
        device.choose(Choice::Server).unwrap();
        device.choose(copy).unwrap();
        device.choose(Choice::Server).unwrap();
        device.stop();
        device.stop();
        let serving = Some(name);
        assert_eq!(*said.lock().unwrap(), [serving.clone(), None, serving.clone(), None]);

        // Kept as the server: said as the next start starts it.
        let (start, _) = recording();
        let (watcher, said) = watching();
        Device::open(Ok(dir), start, watcher).stop();
        assert_eq!(*said.lock().unwrap(), [serving, None]);
    }

    /// `device`'s endpoint, served; its URL and a client sending the token.
    pub(crate) async fn endpoint(device: Device) -> (String, Shared, reqwest::Client) {
        let sign_in = device.sign_in.clone();
        let shared = Arc::new(Mutex::new(device));
        let url = palantarr_sdk::testing::serve(router(shared.clone(), sign_in, "t0ken".into(), None)).await;
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(TOKEN_HEADER, "t0ken".parse().unwrap());
        (format!("{url}/v1/device"), shared, reqwest::Client::builder().default_headers(headers).build().unwrap())
    }

    #[tokio::test]
    async fn the_app_offers_server_or_client_on_first_start() {
        let tmp = TempDir::new("device-first");
        let (start, starts) = recording();
        let (url, _, app) = endpoint(Device::open(Ok(tmp.path().to_owned()), start, unwatched())).await;

        let view: Value = app.get(&url).send().await.unwrap().json().await.unwrap();
        assert_eq!(view["mode"], Value::Null, "{view}");
        assert_eq!(view["offers"], json!(["server", "client", "keep_copy"]));
        assert_eq!(view["local"], Value::Null);
        assert_eq!(starts.lock().unwrap().len(), 0, "nothing started before it's chosen");

        let stranger = reqwest::get(&url).await.unwrap();
        assert_eq!(stranger.status(), StatusCode::UNAUTHORIZED, "no token, no answer");
        let wrong = reqwest::Client::new().get(&url).header(TOKEN_HEADER, "guess").send().await.unwrap();
        assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn the_choice_is_remembered_and_a_client_starts_no_server() {
        let tmp = TempDir::new("device-choice");
        let dir = tmp.path().join("data");
        let (start, starts) = recording();
        let (url, shared, app) = endpoint(Device::open(Ok(dir.clone()), start, unwatched())).await;

        // The server: started, and said where.
        let view: Value = app.put(&url).json(&json!({ "mode": "server" })).send().await.unwrap().json().await.unwrap();
        let local = view["local"].as_str().expect("the embedded server's address").to_owned();
        assert_eq!(view["mode"], "server");
        assert!(reqwest::get(format!("{local}/healthz")).await.unwrap().status().is_success());

        // A client: kept, and the embedded server stopped.
        let to = json!({ "mode": "client", "server": "https://palantarr.example/" });
        let view: Value = app.put(&url).json(&to).send().await.unwrap().json().await.unwrap();
        assert_eq!(
            (&view["mode"], &view["server"], &view["local"]),
            (&json!("client"), &json!("https://palantarr.example"), &Value::Null)
        );
        assert!(reqwest::get(format!("{local}/healthz")).await.is_err(), "stopped for a client");
        let bad = app.put(&url).json(&json!({ "mode": "client", "server": "ftp://x" })).send().await.unwrap();
        assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
        shared.lock().unwrap().stop();
        assert_eq!(starts.lock().unwrap().len(), 1);

        // The next start: a client still, with no server started.
        let (start, starts) = recording();
        let again = Device::open(Ok(dir.clone()), start, unwatched());
        assert_eq!(again.view()["server"], "https://palantarr.example", "{}", again.view());
        assert_eq!(starts.lock().unwrap().len(), 0, "a client starts no embedded server");

        // The server kept: started with the app.
        std::fs::write(dir.join(FILE), r#"{"mode":"server"}"#).unwrap();
        let (start, starts) = recording();
        let mut server = Device::open(Ok(dir.clone()), start, unwatched());
        assert_eq!(starts.lock().unwrap().len(), 1);
        assert!(server.view()["local"].is_string(), "{}", server.view());
        server.stop();

        // One it can't read: said, and asked again.
        std::fs::write(dir.join(FILE), "{").unwrap();
        let (start, _) = recording();
        let unread = Device::open(Ok(dir), start, unwatched()).view();
        assert_eq!(unread["mode"], Value::Null);
        assert!(unread["problem"].as_str().is_some_and(|p| p.contains(FILE)), "{unread}");
    }

    /// Connecting with a copy kept: the embedded server started, following
    /// the server, and the page told to talk to it; remembered, and
    /// restarted for another choice.
    #[tokio::test]
    async fn the_choice_is_remembered_with_keep_a_copy() {
        let tmp = TempDir::new("device-copy");
        let dir = tmp.path().join("data");
        let (start, started) = recording();
        let (url, shared, app) = endpoint(Device::open(Ok(dir.clone()), start, unwatched())).await;

        let copy = json!({ "mode": "client", "server": "http://palantarr.example/", "keep_copy": true });
        let view: Value = app.put(&url).json(&copy).send().await.unwrap().json().await.unwrap();
        assert_eq!((&view["mode"], &view["keep_copy"]), (&json!("client"), &json!(true)), "{view}");
        assert!(view["offers"].as_array().unwrap().contains(&json!("keep_copy")), "{view}");
        let local = view["local"].as_str().expect("the embedded server, for the page to talk to").to_owned();
        let status: Value = reqwest::get(format!("{local}/api/v1/sync/status")).await.unwrap().json().await.unwrap();
        assert_eq!(status["following"], "http://palantarr.example", "{status}");
        shared.lock().unwrap().stop();
        assert_eq!(*started.lock().unwrap(), [Some("http://palantarr.example".to_owned())]);

        // The next start: the copy kept, its server following again.
        let (start, started) = recording();
        let mut again = Device::open(Ok(dir.clone()), start, unwatched());
        assert_eq!(again.view()["keep_copy"], true, "{}", again.view());
        assert!(again.view()["local"].is_string());
        // This device the server instead: started anew, following none.
        again.choose(Choice::Server).unwrap();
        // A client without a copy: none running.
        again
            .choose(Choice::Client {
                server: "http://palantarr.example".into(),
                keep_copy: false,
                profile: None,
                trust: Trust::default(),
            })
            .unwrap();
        assert_eq!((&again.view()["local"], &again.view()["keep_copy"]), (&Value::Null, &json!(false)));
        assert_eq!(*started.lock().unwrap(), [Some("http://palantarr.example".to_owned()), None]);
    }

    /// Data another version made: trying again starts the server again, and
    /// beginning again moves the old data aside, whole, and starts with none.
    #[tokio::test]
    async fn a_server_that_didnt_start_is_tried_again_or_begun_again() {
        let tmp = TempDir::new("device-again");
        let dir = tmp.path().join("data");
        let (start, _) = recording();
        Device::open(Ok(dir.clone()), start, unwatched()).choose(Choice::Server).unwrap();
        let (start, _) = recording();
        Device::open(Ok(dir.clone()), start, unwatched()).stop();
        palantarr_server::testing::made_by_another_version(&dir).await;
        std::fs::create_dir_all(dir.join("kept")).unwrap();
        let old = std::fs::read(dir.join("palantarr.db")).unwrap();

        let (start, starts) = recording();
        let (url, shared, app) = endpoint(Device::open(Ok(dir.clone()), start, unwatched())).await;
        let post = async |what: &str| app.post(format!("{url}/{what}")).send().await.unwrap();
        let view: Value = app.get(&url).send().await.unwrap().json().await.unwrap();
        assert!(view["problem"].as_str().is_some_and(|p| p.contains("another version")), "{view}");
        assert_eq!(view["begins_again"], true, "{view}");

        let tried = post("start").await;
        assert_eq!(tried.status(), StatusCode::OK);
        let tried: Value = tried.json().await.unwrap();
        assert_eq!((&tried["local"], starts.lock().unwrap().len()), (&Value::Null, 2), "started again: {tried}");
        assert_eq!(std::fs::read(dir.join("palantarr.db")).unwrap(), old, "left as it was");

        let begun: Value = post("begin-again").await.json().await.unwrap();
        assert!(begun["local"].is_string(), "{begun}");
        assert_eq!((&begun["problem"], &begun["begins_again"]), (&Value::Null, &json!(false)), "{begun}");
        let aside = PathBuf::from(begun["set_aside"].as_str().expect("where it went"));
        assert!(aside.starts_with(&dir));
        assert_eq!(std::fs::read(aside.join("palantarr.db")).unwrap(), old, "moved, not deleted");
        assert!(dir.join("kept").is_dir() && dir.join(FILE).is_file(), "the rest stays");

        // Only for data it can't open: what's in use is never moved.
        assert_eq!(post("begin-again").await.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert!(shared.lock().unwrap().view()["local"].is_string());
        let stranger = reqwest::Client::new().post(format!("{url}/begin-again")).send().await.unwrap();
        assert_eq!(stranger.status(), StatusCode::UNAUTHORIZED);
        shared.lock().unwrap().stop();
    }

    /// An invite's frontend: kept with the choice, told to the page, and the
    /// copy's server started anew for another.
    #[tokio::test]
    async fn an_invites_profile_is_kept_with_the_choice() {
        let tmp = TempDir::new("device-profile");
        let dir = tmp.path().join("data");
        let (start, started) = recording();
        let (url, shared, app) = endpoint(Device::open(Ok(dir.clone()), start, unwatched())).await;
        let to = |profile: &str| json!({ "mode": "client", "server": "http://palantarr.example", "keep_copy": true, "profile": profile });
        let view: Value = app.put(&url).json(&to("reading")).send().await.unwrap().json().await.unwrap();
        assert_eq!(view["profile"], "reading", "{view}");
        app.put(&url).json(&to("reading")).send().await.unwrap();
        assert_eq!(started.lock().unwrap().len(), 1, "running so already");
        app.put(&url).json(&to("play")).send().await.unwrap();
        assert_eq!(started.lock().unwrap().len(), 2);
        let bad = app.put(&url).json(&to("../admin")).send().await.unwrap();
        assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
        shared.lock().unwrap().stop();

        let (start, _) = recording();
        let mut again = Device::open(Ok(dir), start, unwatched());
        assert_eq!(again.view()["profile"], "play");
        again.stop();
    }

    #[tokio::test]
    async fn only_the_apps_page_has_an_address_looked_at() {
        let tmp = TempDir::new("device-probe");
        let (start, _) = recording();
        let (url, _, app) = endpoint(Device::open(Ok(tmp.path().to_owned()), start, unwatched())).await;
        let there = palantarr_sdk::testing::serve(Router::new()).await;
        let ask = |http: &reqwest::Client, server: &str| {
            http.post(format!("{url}/probe")).json(&json!({ "server": server })).send()
        };
        let said: Value = ask(&app, &there).await.unwrap().json().await.unwrap();
        assert_eq!(said, json!({ "answer": "other" }));
        assert_eq!(ask(&app, "file:///etc").await.unwrap().status(), StatusCode::BAD_REQUEST);
        let stranger = ask(&reqwest::Client::new(), &there).await.unwrap();
        assert_eq!(stranger.status(), StatusCode::UNAUTHORIZED);
    }

    /// What the user said of a server's certificates: read, used and kept by
    /// the endpoint, by the copy kept and by the window; gone with the server.
    #[tokio::test]
    async fn a_servers_own_certificate_is_trusted_as_the_user_said_and_for_it_alone() {
        let (tmp, home) = (TempDir::new("device-trust"), Authority::new("Home"));
        let health = axum::routing::get(async || Json(json!({ "service": "palantarr-server" })));
        let at = home.server("127.0.0.1", Router::new().route("/api/v1/health", health)).await;
        let leaf = home.signs("nas.example.com").0;
        let (url, shared, app) = endpoint(Device::open(Ok(tmp.path().to_owned()), recording().0, unwatched())).await;
        let window = shared.lock().unwrap().window.clone();
        let post = async |to: &str, body: Value| {
            let r = app.post(format!("{url}/{to}")).json(&body).send().await.unwrap();
            (r.status(), r.json::<Value>().await.unwrap())
        };
        let given = |file: &str| json!({ "file": STANDARD.encode(file) });
        let (status, read) = post("authority", given(&home.pem())).await;
        assert_eq!((status, &read["name"]), (StatusCode::OK, &json!("Home")), "{read}");
        let (status, refused) = post("authority", given("a shopping list")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(refused["error"].as_str().unwrap().contains("no certificate"), "{refused}");

        let trust = json!({ "authority": read["pem"] });
        let (_, before) = post("probe", json!({ "server": at })).await;
        assert_eq!(
            (&before["answer"], &before["shown"]["issuer"]),
            (&json!("certificate"), &json!("Home")),
            "{before}"
        );
        assert_eq!(post("probe", json!({ "server": at, "trust": trust })).await.1["answer"], "palantarr");

        let choose = async |body: Value| {
            let r = app.put(&url).json(&body).send().await.unwrap();
            (r.status(), r.json::<Value>().await.unwrap())
        };
        let (status, _) = choose(json!({ "mode": "client", "server": at, "trust": { "authority": "none" } })).await;
        assert!(!status.is_success(), "one that can't be used isn't kept");
        let (_, now) = choose(json!({ "mode": "client", "server": at, "trust": trust })).await;
        assert_eq!(now["trust"], trust, "{now}");
        assert!(window.takes("nas.example.com", &leaf, &[]));
        let again = Device::open(Ok(tmp.path().to_owned()), recording().0, unwatched());
        assert_eq!(again.view()["trust"], trust, "kept");
        assert!(again.window.takes("nas.example.com", &leaf, &[]), "from the start");

        let (_, now) = choose(json!({ "mode": "client", "server": "https://other.example.com" })).await;
        assert_eq!(now["trust"], json!({}), "another server's");
        assert!(!window.takes("nas.example.com", &leaf, &[]));
    }
}
