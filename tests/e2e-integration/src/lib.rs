//! Shared harness for the opt-in live end-to-end tests, against upstreams
//! in Docker containers. How to run them, and what each needs:
//! `docs/developing/palantarr/e2e-tests.md`.

#![allow(clippy::unwrap_used)] // Test support: a panic is the failure report.

pub mod fixtures;
pub mod images;
pub mod plugin;
pub mod seed;
pub mod torrent;
pub mod usenet;

use std::{
    path::PathBuf,
    process::Command,
    sync::{Arc, Mutex},
    time::Duration,
};

use images::Image;
use palantarr_sdk::{
    BrokerRequest, DispatchMode, Manifest, NeededCapability, PluginEvent,
    runtime::{self, Host, Plugin, PluginError, Served},
    testing::{Answer, Upstream, eventually_within},
};
use palantarr_server::{api, registry::Registry, secrets::Sealer};
use serde_json::{Value, json};

/// A throwaway Docker container started with `--rm` and stopped automatically on `Drop`.
pub struct DockerContainer {
    pub id: String,
    pub host_port: u16,
    pub base_url: String,
    temp_dir: Option<PathBuf>,
}

pub struct ContainerSpec<'a> {
    pub image: Image,
    pub container_port: u16,
    pub env: Vec<(&'a str, &'a str)>,
    pub args: Vec<&'a str>,
    pub extra_docker_args: Vec<String>,
    pub temp_dir: Option<PathBuf>,
}

impl DockerContainer {
    pub fn start(spec: ContainerSpec<'_>) -> Self {
        let mut cmd = Command::new("docker");
        cmd.args(["run", "-d", "--rm", "-p", &format!("127.0.0.1:0:{}", spec.container_port)]);
        for (k, v) in &spec.env {
            cmd.args(["-e", &format!("{k}={v}")]);
        }
        for arg in &spec.extra_docker_args {
            cmd.arg(arg);
        }
        cmd.arg(spec.image.as_str());
        for arg in &spec.args {
            cmd.arg(arg);
        }
        let output = cmd.output().expect("failed to invoke docker; is Docker Desktop running?");
        assert!(
            output.status.success(),
            "docker run {} failed:\nstdout: {}\nstderr: {}",
            spec.image.as_str(),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let id = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        let port_out = Command::new("docker")
            .args(["port", &id, &format!("{}/tcp", spec.container_port)])
            .output()
            .expect("docker port failed");
        let port_str = String::from_utf8_lossy(&port_out.stdout);
        let host_port: u16 = port_str
            .lines()
            .next()
            .and_then(|l| l.rsplit(':').next())
            .and_then(|p| p.trim().parse().ok())
            .unwrap_or_else(|| panic!("could not parse docker port output: {port_str:?}"));
        let base_url = format!("http://127.0.0.1:{host_port}");
        Self { id, host_port, base_url, temp_dir: spec.temp_dir }
    }

    /// Runs a command inside the container and returns trimmed stdout.
    pub fn exec(&self, args: &[&str]) -> Result<String, String> {
        let mut cmd = Command::new("docker");
        cmd.args(["exec", &self.id]).args(args);
        let out = cmd.output().map_err(|e| e.to_string())?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).into_owned())
        }
    }

    /// Returns the container's recent stdout + stderr logs.
    pub fn logs(&self) -> String {
        let out = Command::new("docker").args(["logs", "--tail", "100", &self.id]).output();
        match out {
            Ok(o) => format!("{}\n{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)),
            Err(e) => format!("<failed to read logs: {e}>"),
        }
    }

    /// Waits until an HTTP GET to `path` returns any HTTP response (or a matching status).
    pub async fn wait_http(&self, path: &str, timeout: Duration, accept: impl Fn(u16) -> bool) {
        // short: one ask of the many till `timeout`
        let client = reqwest::Client::builder().timeout(Duration::from_secs(3)).build().unwrap();
        let url = format!("{}{path}", self.base_url);
        let accepted = |status: &Option<u16>| status.is_some_and(&accept);
        let ask = || async { client.get(&url).send().await.ok().map(|r| r.status().as_u16()) };
        if accepted(&eventually_within(timeout, Duration::from_millis(500), ask, accepted).await) {
            return;
        }
        panic!(
            "container {} ({url}) did not become ready within {}s.\nLogs:\n{}",
            self.id,
            timeout.as_secs(),
            self.logs()
        );
    }

    /// Leaves the container running past this handle, for whatever runs
    /// next to use (and `docker rm -f`); returns its id, and the folder it
    /// was given, for whatever runs next to remove.
    pub fn keep(self) -> (String, Option<PathBuf>) {
        let kept = (self.id.clone(), self.temp_dir.clone());
        std::mem::forget(self);
        kept
    }

    /// Returns the container's internal IP address on the default bridge network.
    pub fn bridge_ip(&self) -> String {
        let out = Command::new("docker")
            .args(["inspect", "-f", "{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}", &self.id])
            .output()
            .expect("docker inspect failed");
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }
}

impl Drop for DockerContainer {
    fn drop(&mut self) {
        let _ = Command::new("docker").args(["rm", "-fv", &self.id]).output();
        if let Some(dir) = &self.temp_dir {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// A real palantarr server (with secret sealing), in-process, and plugins
/// as the stack runs them: each its own process, registering over HTTP
/// ([`plugin`]). Reports is always one, so every test also proves plugin
/// datasets and canned reports end to end.
pub struct TestStack {
    pub ui: String,
    pub plugins: String,
    pub http: reqwest::Client,
    running: Vec<(String, plugin::Process)>,
    driver: Driver,
    driver_host: Host,
    driving: Option<Served>,
}

/// The suite's own plugin: it calls the plugins under test as any plugin
/// calls another, through the server's broker, declaring each capability
/// it calls as it first calls it; and it hears every event.
#[derive(Clone, Default)]
struct Driver {
    needs: Arc<Mutex<Vec<String>>>,
    heard: Arc<Mutex<Vec<PluginEvent>>>,
}

const DRIVER: &str = "e2e-driver";

#[async_trait::async_trait]
impl Plugin for Driver {
    fn manifest(&self) -> Manifest {
        let needs = self.needs.lock().unwrap();
        let one = |c: &String| NeededCapability { mode: DispatchMode::One, ..NeededCapability::new(c.clone()) };
        Manifest {
            id: DRIVER.into(),
            name: "End-to-end tests".into(),
            needs: needs.iter().map(one).collect(),
            subscriptions: vec!["*".into()],
            ..Manifest::default()
        }
    }

    async fn on_event(&self, event: PluginEvent) -> Result<(), PluginError> {
        self.heard.lock().unwrap().push(event);
        Ok(())
    }
}

async fn spawn(router: axum::Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    format!("http://{addr}")
}

impl TestStack {
    pub async fn start() -> Self {
        let state =
            api::AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, false)
                .with_sealer(Sealer::from_key("0123456789abcdef0123456789abcdef").unwrap());
        let ui = spawn(api::router(state.clone())).await;
        let plugins = spawn(api::plugin_router(state)).await;
        let driver = Driver::default();
        let driving = runtime::bind().await.unwrap().serve(driver.clone(), &plugins, None);
        let driver_host = driving.host.clone();
        driver_host.register().await.unwrap_or_else(|e| panic!("registering {DRIVER}: {e}"));
        let mut stack = Self {
            ui,
            plugins,
            http: reqwest::Client::new(),
            running: vec![],
            driver,
            driver_host,
            driving: Some(driving),
        };
        stack.mount("reports", json!({})).await;
        stack
    }

    /// Builds and starts `plugins/<name>`, approves what it declares
    /// (acting permissions, the capabilities it needs, the events it hears)
    /// as an admin would,
    /// waits for it to register, then stores `settings` ([`Self::configure`]).
    /// Its id.
    pub async fn mount(&mut self, name: &str, settings: Value) -> String {
        let built = name.to_owned();
        let binary = tokio::task::spawn_blocking(move || plugin::build(&built)).await.unwrap();
        let manifest = plugin::manifest(&binary);
        let id = manifest.id.clone();
        for grant in palantarr_server::broker::asked(&manifest) {
            self.approve(&id, &grant).await;
        }
        let process = plugin::Process::start(&binary, &id, &self.plugins);
        let (within, every) = (Duration::from_secs(30), Duration::from_millis(200));
        let registered = eventually_within(within, every, || self.setting_sources(&id), Option::is_some).await;
        assert!(registered.is_some(), "{id} didn't register.\nLogs:\n{}", process.logs());
        self.running.push((id.clone(), process));
        self.configure(&id, settings).await;
        id
    }

    /// Kills the mounted plugin `id`, whatever it's doing, and starts it
    /// again, once it answers.
    pub async fn restart(&mut self, id: &str) {
        let process =
            &mut self.running.iter_mut().find(|(i, _)| i == id).unwrap_or_else(|| panic!("{id} isn't mounted")).1;
        process.restart();
        let url = format!("{}/healthz", process.url);
        let up = || async { self.http.get(&url).send().await.is_ok_and(|r| r.status().is_success()) };
        assert!(eventually_within(Duration::from_secs(60), Duration::from_millis(100), up, |up| *up).await, "{id}");
    }

    /// Stores the mounted plugin `id`'s `settings` through `PUT
    /// /api/v1/plugins/{id}/settings` and waits for it to take them: for
    /// the first time, until it says they're stored; a change to one
    /// stored already, a test waits for what it changes.
    pub async fn configure(&self, id: &str, settings: Value) {
        let process = &self.running.iter().find(|(i, _)| i == id).unwrap_or_else(|| panic!("{id} isn't mounted")).1;
        let (within, every) = (Duration::from_secs(30), Duration::from_millis(200));
        if let Some(values) = settings.as_object().filter(|o| !o.is_empty()) {
            let resp = self
                .http
                .put(format!("{}/api/v1/plugins/{id}/settings", self.ui))
                .json(&json!({ "values": values }))
                .send()
                .await
                .unwrap();
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            assert!(status.is_success(), "PUT settings for {id} failed ({status}): {text}");
            // Asked to register now, as the server asks, it fetches them.
            let r = self.http.post(format!("{}/v1/registration", process.url)).send().await.unwrap();
            assert!(r.status().is_success(), "asking {id} to register: {}", r.status());
            let taken = |sources: &serde_json::Map<String, Value>| {
                values.keys().all(|k| sources.get(k).and_then(Value::as_str) == Some("stored"))
            };
            let sources = eventually_within(
                within,
                every,
                || async { self.setting_sources(id).await.unwrap_or_default() },
                taken,
            )
            .await;
            assert!(taken(&sources), "{id} didn't take its settings: {sources:?}\n{}", process.logs());
        }
    }

    /// Approves `consumer`'s use of `grant`, as an admin.
    async fn approve(&self, consumer: &str, grant: &str) {
        let r = self
            .http
            .put(format!("{}/api/v1/broker/grants/{consumer}/{grant}", self.ui))
            .json(&json!({ "approved": true }))
            .send()
            .await
            .unwrap();
        assert!(r.status().is_success(), "approving {grant} for {consumer}: {}", r.status());
    }

    /// Where each of a registered plugin's settings comes from, as it says.
    async fn setting_sources(&self, id: &str) -> Option<serde_json::Map<String, Value>> {
        let (status, view) = self.get_json(&format!("plugins/{id}/settings")).await;
        (status == 200).then(|| {
            let settings = view["settings"].as_array().cloned().unwrap_or_default();
            settings.iter().map(|s| (s["id"].as_str().unwrap_or_default().into(), s["source"].clone())).collect()
        })
    }

    /// Asks the mounted plugin `id` for `capability`, through the broker
    /// as a plugin would; its answer, or the broker's failures.
    pub async fn call(&self, id: &str, capability: &str, payload: Value) -> Result<Value, String> {
        let declared = {
            let mut needs = self.driver.needs.lock().unwrap();
            let new = !needs.iter().any(|c| c == capability);
            if new {
                needs.push(capability.to_owned());
            }
            !new
        };
        if !declared {
            self.approve(DRIVER, capability).await;
            self.driver_host.register().await.map_err(|e| e.to_string())?;
        }
        let req = BrokerRequest::new(capability).plugin(id).payload(payload);
        let answered = self.driver_host.call_capability(&req).await.map_err(|e| e.to_string())?;
        match answered.answers.into_iter().next() {
            Some(a) => Ok(a.payload),
            None => Err(format!("{capability} from {id}: {:?}", answered.failures)),
        }
    }

    /// Runs `job` of the mounted plugin `id` now, as an admin; how it went
    /// (`ok`, `message`).
    pub async fn run_job(&self, id: &str, job: &str) -> Value {
        let (status, run) = self.post_json(&format!("jobs/{id}/{job}/run"), json!({})).await;
        assert_eq!(status, 200, "running {id}'s {job}: {run}");
        run
    }

    /// The events the stack's plugins have sent, as a subscriber hears them.
    pub fn events(&self) -> Vec<PluginEvent> {
        self.driver.heard.lock().unwrap().clone()
    }

    /// The end of the mounted plugin `id`'s output.
    pub fn logs(&self, id: &str) -> String {
        self.running.iter().find(|(i, _)| i == id).map(|(_, p)| p.logs()).unwrap_or_default()
    }

    pub async fn get_json(&self, path: &str) -> (u16, Value) {
        let r = self.http.get(format!("{}/api/v1/{path}", self.ui)).send().await.unwrap();
        let status = r.status().as_u16();
        let body = r.json().await.unwrap_or(Value::Null);
        (status, body)
    }

    pub async fn post_json(&self, path: &str, body: Value) -> (u16, Value) {
        let r = self.http.post(format!("{}/api/v1/{path}", self.ui)).json(&body).send().await.unwrap();
        let status = r.status().as_u16();
        let body = r.json().await.unwrap_or(Value::Null);
        (status, body)
    }

    /// The image at `path`, as the server gives it a browser (`/api/v1/...`):
    /// its content type and bytes. Asked again a few times when it can't be
    /// had: a public site fails at times.
    pub async fn image(&self, path: &str) -> (String, Vec<u8>) {
        let mut last = String::new();
        // short: a public site that fails five times is down
        for _ in 0..5 {
            let r = self.http.get(format!("{}{path}", self.ui)).send().await.unwrap();
            if r.status().is_success() {
                let content_type = r.headers()[reqwest::header::CONTENT_TYPE].to_str().unwrap().to_owned();
                return (content_type, r.bytes().await.unwrap().to_vec());
            }
            last = format!("{}: {}", r.status(), r.text().await.unwrap_or_default());
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
        panic!("{path}: {last}")
    }

    /// The first bytes of the library row `item`'s first file, by a grant
    /// as a player has them; asked again a few times, as [`Self::image`].
    pub async fn first_bytes(&self, item: &Value) -> Vec<u8> {
        let part = |key: &str| palantarr_sdk::http::encode_component(item[key].as_str().unwrap());
        let at = format!("downloads/{}/{}/{}", part("plugin"), part("media_type"), part("id"));
        let mut last = String::new();
        // short: a public site that fails five times is down
        for _ in 0..5 {
            let (_, listed) = self.get_json(&format!("{at}/assets")).await;
            if let Some(asset) = listed["assets"][0]["id"].as_str() {
                let asset = palantarr_sdk::http::encode_component(asset);
                let (_, grant) = self.post_json(&format!("{at}/grant/{asset}"), Value::Null).await;
                let url = format!("{}{}", self.ui, grant["url"].as_str().unwrap_or_else(|| panic!("{grant}")));
                let r = self.http.get(url).header(reqwest::header::RANGE, "bytes=0-15").send().await.unwrap();
                if r.status() == reqwest::StatusCode::PARTIAL_CONTENT {
                    return r.bytes().await.unwrap().to_vec();
                }
                last = format!("{}: {}", r.status(), r.text().await.unwrap_or_default());
            } else {
                last = listed.to_string();
            }
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
        panic!("{at}: {last}")
    }

    /// Asserts that Doctor reports all checks for `plugin_id` (or the named checks) as passing.
    pub async fn assert_doctor_checks(&self, plugin_id: &str, expected_checks: &[&str]) -> Value {
        let r = self.http.get(format!("{}/api/v1/doctor", self.ui)).send().await.unwrap();
        let status = r.status().as_u16();
        let text = r.text().await.unwrap();
        assert_eq!(status, 200, "GET /doctor failed: {text}");
        let checks = palantarr_sdk::testing::doctor_checks(&text);
        let doc = Value::from(checks.clone());
        for cid in expected_checks {
            let full_id = format!("plugin-check:{plugin_id}:{cid}");
            let found = checks
                .iter()
                .find(|c| c["id"].as_str() == Some(full_id.as_str()))
                .unwrap_or_else(|| panic!("Doctor missing check {full_id} in {doc}"));
            assert_eq!(found["ok"].as_bool(), Some(true), "Doctor check {full_id} did not pass: {found}");
        }
        doc
    }

    /// Runs every canned report contributed by `plugin_id` through the real `Reports`
    /// plugin and asserts each executes with HTTP 200 and zero plugin failures.
    pub async fn assert_all_canned_reports_run(&self, plugin_id: &str) -> usize {
        let (status, list) = self.get_json("plugins/reports/app/reports").await;
        assert_eq!(status, 200, "GET reports failed: {list}");
        let plugin_reports: Vec<Value> = list["plugin_reports"]
            .as_array()
            .expect("plugin_reports array")
            .iter()
            .filter(|r| r["plugin"].as_str() == Some(plugin_id))
            .cloned()
            .collect();
        assert!(!plugin_reports.is_empty(), "expected canned reports from {plugin_id}");
        for rep in &plugin_reports {
            let (st, res) = self.post_json("plugins/reports/app/run", json!({ "spec": rep })).await;
            assert_eq!(st, 200, "report {} failed: {res}", rep["name"]);
            assert_eq!(res["failures"], json!([]), "report {} had dataset failures: {res}", rep["name"]);
        }
        plugin_reports.len()
    }
}

impl Drop for TestStack {
    fn drop(&mut self) {
        if let Some(driving) = self.driving.take() {
            driving.stop();
        }
    }
}

/// An nginx serving `dir`'s files, read-only, with `conf` as its site
/// when given; other containers reach it at its bridge IP.
pub async fn serve_files(dir: &std::path::Path, conf: Option<&std::path::Path>) -> DockerContainer {
    let mut mounts = vec!["-v".into(), format!("{}:/usr/share/nginx/html:ro", dir.display())];
    if let Some(conf) = conf {
        mounts.extend(["-v".into(), format!("{}:/etc/nginx/conf.d/default.conf:ro", conf.display())]);
    }
    let c = DockerContainer::start(ContainerSpec {
        image: images::NGINX,
        container_port: 80,
        env: vec![],
        args: vec![],
        extra_docker_args: mounts,
        temp_dir: None,
    });
    c.wait_http("/", Duration::from_secs(30), |s| s != 502 && s != 503).await;
    c
}

/// `files` (name, bytes) as an nginx autoindex lists them at `/{dir}/`, and
/// each file under it: a local open directory, for an indexer to read.
pub async fn serve_listing(dir: &'static str, files: Vec<(&'static str, Vec<u8>)>) -> Upstream {
    let rows: String = files
        .iter()
        .map(|(name, bytes)| format!("<a href=\"{name}\">{name}</a>    12-May-2010 21:36    {}\n", bytes.len()))
        .collect();
    let page = format!(
        "<html><head><title>Index of /{dir}/</title></head><body><h1>Index of /{dir}/</h1><hr><pre>\
         <a href=\"../\">../</a>\n{rows}</pre><hr></body></html>"
    );
    let listed = format!("/{dir}/");
    Upstream::start(move |asked| {
        if asked.path == listed {
            return Answer::text("text/html", page.clone());
        }
        let name = asked.path.strip_prefix(&listed).unwrap_or_default();
        let file = files.iter().find(|(n, _)| *n == name);
        file.map_or(Answer::status(404), |(n, b)| {
            Answer::text(palantarr_sdk::content_type_of(n).unwrap_or("application/octet-stream"), b.clone())
        })
    })
    .await
}

/// A booted, wizard-completed throwaway Jellyfin or Emby container with admin credentials.
pub struct BootstrappedMediaServer {
    pub container: DockerContainer,
    pub username: &'static str,
    pub password: &'static str,
    pub user_id: String,
    pub api_key: String,
}

/// Where a container sees the folder it shares with the test.
pub const SHARED: &str = "/data";

/// What has a container see `shared` at [`SHARED`], if anything.
fn sharing(shared: Option<&std::path::Path>) -> Vec<String> {
    shared.map(|at| ["-v".into(), format!("{}:{SHARED}", at.display())]).into_iter().flatten().collect()
}

/// Starts a fresh `jellyfin/jellyfin:latest` container, completes the startup
/// wizard via REST, authenticates as `admin`, and mints a real API key.
pub async fn bootstrap_jellyfin(device_id: &str) -> BootstrappedMediaServer {
    bootstrap_jellyfin_sharing(device_id, None).await
}

/// [`bootstrap_jellyfin`], seeing `shared` at [`SHARED`].
pub async fn bootstrap_jellyfin_sharing(device_id: &str, shared: Option<&std::path::Path>) -> BootstrappedMediaServer {
    wizard(crate::images::JELLYFIN, device_id, shared).await
}

/// Emby, as [`bootstrap_jellyfin`]: its wizard answers the same calls.
pub async fn bootstrap_emby(device_id: &str) -> BootstrappedMediaServer {
    wizard(crate::images::EMBY, device_id, None).await
}

async fn wizard(image: images::Image, device_id: &str, shared: Option<&std::path::Path>) -> BootstrappedMediaServer {
    const USERNAME: &str = "admin";
    const PASSWORD: &str = "TestPassword123!";

    let container = DockerContainer::start(ContainerSpec {
        image,
        container_port: 8096,
        env: vec![],
        args: vec![],
        extra_docker_args: sharing(shared),
        temp_dir: None,
    });
    container.wait_http("/Startup/Configuration", Duration::from_secs(90), |s| s == 200).await;
    // Brief settle pause while Kestrel finishes startup middleware initialization.
    tokio::time::sleep(Duration::from_secs(2)).await;

    let http = reqwest::Client::new();
    let base = &container.base_url;
    let auth_client = format!(r#"MediaBrowser Client="e2e", Device="test", DeviceId="{device_id}", Version="1.0""#);

    let r = http
        .post(format!("{base}/Startup/Configuration"))
        .header("Authorization", &auth_client)
        .json(&json!({ "UICulture": "en-US", "MetadataCountryCode": "US", "PreferredMetadataLanguage": "en" }))
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success(), "Startup/Configuration failed: {}", r.status());

    let _ = http.get(format!("{base}/Startup/FirstUser")).header("Authorization", &auth_client).send().await.unwrap();
    let r = http
        .post(format!("{base}/Startup/User"))
        .header("Authorization", &auth_client)
        .json(&json!({ "Name": USERNAME, "Password": PASSWORD }))
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success(), "Startup/User failed: {}", r.status());

    let r = http.post(format!("{base}/Startup/Complete")).header("Authorization", &auth_client).send().await.unwrap();
    assert!(r.status().is_success(), "Startup/Complete failed: {}", r.status());

    let login: Value = http
        .post(format!("{base}/Users/AuthenticateByName"))
        .header("Authorization", &auth_client)
        .json(&json!({ "Username": USERNAME, "Pw": PASSWORD }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let access_token = login["AccessToken"].as_str().expect("AccessToken");
    let user_id = login["User"]["Id"].as_str().expect("User.Id").to_owned();
    let auth_user = format!(r#"{auth_client}, Token="{access_token}""#);

    let r =
        http.post(format!("{base}/Auth/Keys?app=palantarr")).header("Authorization", &auth_user).send().await.unwrap();
    assert!(r.status().is_success(), "POST /Auth/Keys failed: {}", r.status());

    let keys: Value = http
        .get(format!("{base}/Auth/Keys"))
        .header("Authorization", &auth_user)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let api_key = keys["Items"][0]["AccessToken"].as_str().expect("minted API key").to_owned();

    BootstrappedMediaServer { container, username: USERNAME, password: PASSWORD, user_id, api_key }
}

/// A fresh qBittorrent and the temporary password it printed for `admin`.
pub struct BootedQBittorrent {
    pub container: DockerContainer,
    pub password: String,
}

/// What qBittorrent logs before its temporary password.
const QBITTORRENT_SAYS: &str = "temporary password is provided for this session:";

/// Starts `lscr.io/linuxserver/qbittorrent:latest` with Host header checks
/// off (Docker's port is random), CSRF checks on or off, and waits for its
/// temporary password, set never to seed.
pub async fn boot_qbittorrent(csrf: bool) -> BootedQBittorrent {
    boot_qbittorrent_sharing(csrf, None).await
}

/// [`boot_qbittorrent`], seeing `shared` at [`SHARED`], what it writes there
/// anyone's to change.
pub async fn boot_qbittorrent_sharing(csrf: bool, shared: Option<&std::path::Path>) -> BootedQBittorrent {
    let tmp = std::env::temp_dir().join(format!("palantarr-qbt-{}-{}", std::process::id(), csrf));
    let cfg = tmp.join("qBittorrent");
    std::fs::create_dir_all(&cfg).unwrap();
    std::fs::write(
        cfg.join("qBittorrent.conf"),
        format!("[Preferences]\nWebUI\\HostHeaderValidation=false\nWebUI\\CSRFProtection={csrf}\n"),
    )
    .unwrap();
    let container = DockerContainer::start(ContainerSpec {
        image: crate::images::QBITTORRENT,
        container_port: 8080,
        env: vec![("PUID", "1000"), ("PGID", "1000"), ("UMASK", "000"), ("TZ", "UTC"), ("WEBUI_PORT", "8080")],
        args: vec![],
        extra_docker_args: [vec!["-v".into(), format!("{}:/config", tmp.display())], sharing(shared)].concat(),
        temp_dir: Some(tmp),
    });
    container.wait_http("/", Duration::from_secs(60), |s| s == 200 || s == 401 || s == 403).await;
    let said = |logs: &String| {
        logs.lines()
            .find_map(|l| l.split_once(QBITTORRENT_SAYS))
            .map(|(_, pw)| pw.trim().to_owned())
            .filter(|p| !p.is_empty())
    };
    let logs = eventually_within(
        Duration::from_secs(60),
        Duration::from_millis(500),
        || async { container.logs() },
        |l| said(l).is_some(),
    )
    .await;
    let password = said(&logs).unwrap_or_else(|| panic!("no qBittorrent temporary password in its logs:\n{logs}"));
    let qbt = BootedQBittorrent { container, password };
    // A CI runner never seeds: a finished torrent stops at ratio 0, and no
    // peers are looked for beyond the torrent's own sources.
    let never_seed = json!({
        "max_ratio_enabled": true, "max_ratio": 0, "max_ratio_act": 0,
        "dht": false, "pex": false, "lsd": false, "upnp": false
    });
    let session = qbt.sign_in().await;
    let r =
        qbt.form(Some(&session), "app/setPreferences", format!("json={}", form_encode(&never_seed.to_string()))).await;
    assert!(r.status().is_success(), "setting preferences: {}", r.status());
    qbt
}

/// Percent-encodes a form value.
pub fn form_encode(value: &str) -> String {
    value
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

impl BootedQBittorrent {
    /// Signs in as `admin`; the session cookie.
    pub async fn sign_in(&self) -> String {
        let r = self.form(None, "auth/login", format!("username=admin&password={}", self.password)).await;
        assert!(r.status().is_success(), "signing in: {}", r.status());
        r.headers()["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_owned()
    }

    /// POSTs a form to its Web API (`/api/v2/{path}`), as its UI does.
    pub async fn form(&self, session: Option<&str>, path: &str, body: String) -> reqwest::Response {
        let base = &self.container.base_url;
        let mut r = reqwest::Client::new()
            .post(format!("{base}/api/v2/{path}"))
            .header("Referer", base)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(body);
        if let Some(cookie) = session {
            r = r.header("Cookie", cookie);
        }
        r.send().await.unwrap()
    }

    /// Its preferences, as `app/preferences` answers.
    pub async fn preferences(&self) -> Value {
        let base = &self.container.base_url;
        let session = self.sign_in().await;
        let r = reqwest::Client::new()
            .get(format!("{base}/api/v2/app/preferences"))
            .header("Referer", base)
            .header("Cookie", session)
            .send()
            .await
            .unwrap();
        assert!(r.status().is_success(), "reading preferences: {}", r.status());
        r.json().await.unwrap()
    }
}

/// A Seerr signed in through a fresh Jellyfin, which it needs running.
pub struct BootedSeerr {
    pub container: DockerContainer,
    pub jellyfin: BootstrappedMediaServer,
}

/// Starts `ghcr.io/seerr-team/seerr:v3.5.2` with `api_key`, paired with a
/// fresh Jellyfin (its first admin) and initialized.
pub async fn boot_seerr(api_key: &str) -> BootedSeerr {
    let jf = bootstrap_jellyfin("e2e-seerr").await;
    let jf_ip = jf.container.bridge_ip();
    let http = reqwest::Client::new();

    let container = DockerContainer::start(ContainerSpec {
        image: crate::images::SEERR,
        container_port: 5055,
        env: vec![("TZ", "UTC"), ("PORT", "5055"), ("API_KEY", api_key)],
        args: vec![],
        extra_docker_args: vec![],
        temp_dir: None,
    });
    container.wait_http("/api/v1/status", Duration::from_secs(90), |s| s == 200).await;

    let auth_resp = http
        .post(format!("{}/api/v1/auth/jellyfin", container.base_url))
        .json(&json!({
            "username": jf.username,
            "password": jf.password,
            "hostname": jf_ip,
            "port": 8096,
            "useSsl": false,
            "urlBase": "",
            "email": "admin@example.com",
            "serverType": 2
        }))
        .send()
        .await
        .unwrap();
    let auth_status = auth_resp.status();
    let cookie: String = auth_resp
        .headers()
        .get_all(reqwest::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .filter_map(|s| s.split(';').next())
        .collect::<Vec<_>>()
        .join("; ");
    let auth_body = auth_resp.text().await.unwrap_or_default();
    assert!(auth_status.is_success(), "Seerr POST /api/v1/auth/jellyfin failed ({auth_status}): {auth_body}");

    let init_resp = http
        .post(format!("{}/api/v1/settings/initialize", container.base_url))
        .header(reqwest::header::COOKIE, &cookie)
        .send()
        .await
        .unwrap();
    assert!(
        init_resp.status().is_success(),
        "Seerr POST /api/v1/settings/initialize failed ({}): {}",
        init_resp.status(),
        init_resp.text().await.unwrap_or_default()
    );

    BootedSeerr { container, jellyfin: jf }
}

/// Whether `text` is anywhere in `v`: a live suite's check that what it
/// seeded came back.
pub fn says(v: &Value, text: &str) -> bool {
    match v {
        Value::String(s) => s.contains(text),
        Value::Array(a) => a.iter().any(|x| says(x, text)),
        Value::Object(o) => o.values().any(|x| says(x, text)),
        _ => false,
    }
}
