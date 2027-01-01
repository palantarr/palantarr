//! A made-up rclone: a release whose program says it serves, as rclone does,
//! and a stand-in of its remote control, one storage behind every remote.

use std::{
    collections::BTreeMap,
    io::{Cursor, Write as _},
    path::Path,
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{Path as At, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use futures::StreamExt as _;
use palantarr_plugin_rclone_integration::{ID, Rclone};
use palantarr_sdk::{
    FileBytes, Manifest, OwnStorage, StorageLink,
    runtime::{self, Host, Plugin},
    testing::{FakeServer, TempDir},
};
use serde_json::{Value, json};
use tokio::sync::{MutexGuard, mpsc};

/// The host an admin lets users link.
pub const NEAR: &str = "192.168.1.5";
pub const PASSWORD: &str = "right-pass-7Q";
const KEY: &str = "ssh-ed25519 AAAAshown";

/// What the storage has, and how rclone behaves.
#[derive(Default)]
pub struct Kept {
    /// By their path from the storage's top.
    pub files: BTreeMap<String, Vec<u8>>,
    /// By name: what each speaks, and its options.
    pub remotes: BTreeMap<String, (String, Value)>,
    /// What was asked, by which call, in order.
    pub calls: Vec<(String, Value)>,
    /// The calls that fail, each as rclone would say it.
    pub fails: BTreeMap<&'static str, (u16, &'static str)>,
    /// A file read ends half way.
    pub cut: bool,
}

type Failure = (u16, String);

impl Kept {
    /// The path from the storage's top of what's at `path` of `fs`, and
    /// whether its names are encrypted.
    fn at(&self, fs: &str, path: &str) -> Result<(String, bool), Failure> {
        let (name, top) = fs.split_once(':').unwrap();
        let gone = || (500, format!("failed to make Fs: didn't find section in config file ({name:?})"));
        let (speaks, options) = self.remotes.get(name).ok_or_else(gone)?;
        if speaks == "crypt" {
            let (under, _) = self.at(options["remote"].as_str().unwrap(), "")?;
            return Ok((join(&under, &hidden(path)), true));
        }
        if options["pass"].as_str().is_some_and(|p| p != PASSWORD) {
            let said = format!("error in ListJSON: couldn't connect as ada:{}: 401 Unauthorized", options["pass"]);
            return Err((500, said));
        }
        Ok((join(top, path), false))
    }

    fn list(&self, asked: &Value) -> Result<Value, Failure> {
        let (fs, path) = (asked["fs"].as_str().unwrap(), asked["remote"].as_str().unwrap());
        let (under, secret) = self.at(fs, path)?;
        let (root, _) = self.at(fs, "")?;
        let deep = match (asked["opt"]["recurse"] == true, asked["_config"]["MaxDepth"].as_u64()) {
            (false, _) => 1,
            (true, depth) => depth.unwrap_or(u64::MAX),
        };
        let inside = |p: &str| Some(p.strip_prefix(&under)?.trim_start_matches('/').split('/').count() as u64);
        let all: Vec<_> = self.files.iter().filter(|(p, _)| is_under(p, &under)).collect();
        if all.is_empty() {
            return Err((404, "error in ListJSON: directory not found".into()));
        }
        let listed = all.into_iter().filter(|(p, _)| inside(p).is_some_and(|d| d <= deep)).map(|(p, bytes)| {
            let path = p.strip_prefix(&root).unwrap().trim_start_matches('/');
            let path = if secret { shown(path) } else { path.to_owned() };
            json!({ "Path": path, "Size": bytes.len(), "ModTime": "2026-03-01T10:00:00Z", "IsDir": false })
        });
        Ok(json!({ "list": listed.collect::<Vec<_>>() }))
    }

    fn answer(&mut self, what: &str, asked: &Value) -> Result<Value, Failure> {
        let text = |field: &str| asked[field].as_str().unwrap_or_default().to_owned();
        match what {
            "config/create" => {
                let mut options = asked["parameters"].clone();
                if text("type") == "sftp" && options["pin_host_key"] == "true" {
                    options["host_keys"] = json!(KEY);
                }
                self.remotes.insert(text("name"), (text("type"), options));
                Ok(json!({}))
            }
            "config/get" => Ok(self.remotes[&text("name")].1.clone()),
            "config/delete" => Ok(self.remotes.remove(&text("name")).map(|_| json!({})).unwrap()),
            "operations/list" => self.list(asked),
            "operations/stat" => {
                let (at, _) = self.at(&text("fs"), &text("remote"))?;
                let item = match self.files.contains_key(&at) {
                    true => json!({ "IsDir": false }),
                    false if self.files.keys().any(|p| is_under(p, &at)) => json!({ "IsDir": true }),
                    false => Value::Null,
                };
                Ok(json!({ "item": item }))
            }
            "operations/purge" => {
                let (at, _) = self.at(&text("fs"), &text("remote"))?;
                self.files.retain(|p, _| !is_under(p, &at));
                Ok(json!({}))
            }
            "operations/deletefile" => {
                let (at, _) = self.at(&text("fs"), &text("remote"))?;
                Ok(self.files.remove(&at).map(|_| json!({})).unwrap())
            }
            other => panic!("{other} isn't one of its calls"),
        }
    }
}

fn join(top: &str, path: &str) -> String {
    [top, path].iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join("/")
}

fn is_under(path: &str, folder: &str) -> bool {
    folder.is_empty() || path.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/'))
}

/// A path as an encrypted remote names it: no part of it to be read.
fn hidden(path: &str) -> String {
    path.split('/').map(hex::encode).collect::<Vec<_>>().join("/")
}

fn shown(path: &str) -> String {
    let part = |p| String::from_utf8(hex::decode(p).unwrap()).unwrap();
    path.split('/').map(part).collect::<Vec<_>>().join("/")
}

/// A server with the plugin on it, rclone made up.
pub struct There {
    pub server: FakeServer,
    pub kept: Arc<Mutex<Kept>>,
    pub plugin: Rclone,
    folder: TempDir,
    host: Host,
    /// One at a time: a program just written isn't run while another test's
    /// process, begun meanwhile, still has it open.
    _turn: MutexGuard<'static, ()>,
}

static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

impl There {
    /// With rclone approved and fetched.
    pub async fn ready() -> There {
        let there = There::start().await;
        there.fetched(&there.script());
        there
    }

    /// With nothing fetched yet.
    pub async fn start() -> There {
        let turn = TURN.lock().await;
        let (server, folder) = (FakeServer::start().await, TempDir::new("rclone"));
        let plugin = Rclone::unpacking_in(folder.path().join("run"));
        let mut manifest: Manifest = plugin.manifest();
        manifest.settings[0].default = Some(json!(format!("{NEAR}, fd00::5, 127.0.0.1")));
        assert_eq!((manifest.id.as_str(), manifest.settings[0].id.as_str()), (ID, "localHosts"));
        let host = Host::for_manifest(server.url(), "http://127.0.0.1:9", None, &manifest);
        There { server, kept: Arc::default(), plugin, folder, host, _turn: turn }
    }

    /// Runs `task` as the plugin.
    pub async fn within<F: Future>(&self, task: F) -> F::Output {
        runtime::within(self.host.clone(), task).await
    }

    pub fn storage(&self) -> &dyn OwnStorage {
        self.plugin.own_storage().unwrap()
    }

    /// The path of the release for this machine.
    fn release(&self) -> String {
        let arch = if cfg!(target_arch = "aarch64") { "arm64" } else { "amd64" };
        let files = self.plugin.manifest().file_sets.remove(0).files;
        files.into_iter().map(|f| f.path).find(|p| p.contains(arch)).unwrap()
    }

    /// A release with `program` in it is fetched already.
    pub fn fetched(&self, program: &str) {
        let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
        zip.start_file("rclone-v1/rclone", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(program.as_bytes()).unwrap();
        self.offered(&zip.finish().unwrap().into_inner());
        self.arrives(None);
    }

    /// `release` can be fetched.
    pub fn offered(&self, release: &[u8]) {
        self.server.set_file("rclone", &self.release(), release);
    }

    pub fn arrives(&self, failed: Option<&str>) {
        self.server.set_file_arrives("rclone", &self.release(), failed);
    }

    /// Says it serves where the stand-in does, and what it was run with.
    pub fn script(&self) -> String {
        let said = self.folder.path().join("said");
        let port = serve(self.kept.clone(), &said);
        let said = said.display();
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$RCLONE_RC_PASS\" $$ \"$@\" > '{said}'\n\
             echo 'NOTICE: Config file not found - using defaults' >&2\n\
             echo 'NOTICE: Serving remote control on http://127.0.0.1:{port}/' >&2\nexec sleep 600\n"
        )
    }

    /// What it was run with: its password, its process, its options.
    pub fn said(&self) -> (String, String, Vec<String>) {
        let said = std::fs::read_to_string(self.folder.path().join("said")).unwrap();
        let mut lines = said.lines().map(str::to_owned);
        (lines.next().unwrap(), lines.next().unwrap(), lines.collect())
    }

    /// rclone ends by itself.
    pub async fn ends(&self) {
        let (_, process, _) = self.said();
        let killed = tokio::process::Command::new("sh").args(["-c", &format!("kill -9 {process}")]).status().await;
        assert!(killed.unwrap().success());
    }

    /// The names of the files there.
    pub fn names(&self) -> Vec<String> {
        self.kept.lock().unwrap().files.keys().cloned().collect()
    }

    /// The calls of `what`, by what each asked.
    pub fn asked(&self, what: &str) -> Vec<Value> {
        let kept = self.kept.lock().unwrap();
        kept.calls.iter().filter(|(w, _)| w == what).map(|(_, asked)| asked.clone()).collect()
    }
}

pub fn link(kind: &str, values: &Value) -> StorageLink {
    let mut all = json!({ "host": NEAR, "share": "files", "user": "ada", "password": PASSWORD, "folder": "mine" });
    all.as_object_mut().unwrap().extend(values.as_object().unwrap().clone());
    StorageLink { kind: kind.into(), values: serde_json::from_value(all).unwrap() }
}

/// A file of `size` bytes, of which `parts` come: then `ends`, if it does.
pub fn bytes(size: u64, parts: &[&str], ends: Option<&str>) -> FileBytes {
    let (tx, chunks) = mpsc::channel(parts.len() + 1);
    let parts = parts.iter().map(|p| Ok(p.as_bytes().to_vec())).chain(ends.map(|why| Err(why.to_owned())));
    parts.for_each(|p| tx.try_send(p).unwrap());
    FileBytes { size, chunks }
}

#[derive(Clone)]
struct Rcd {
    kept: Arc<Mutex<Kept>>,
    said: std::path::PathBuf,
}

fn serve(kept: Arc<Mutex<Kept>>, said: &Path) -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let state = Rcd { kept, said: said.to_owned() };
    let app = Router::new().route("/{*what}", post(called).get(read)).with_state(state);
    let listener = tokio::net::TcpListener::from_std(listener).unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    port
}

impl Rcd {
    /// Only who has the password it was started with is answered.
    fn refuses(&self, headers: &HeaderMap) -> Option<Response> {
        let said = std::fs::read_to_string(&self.said).unwrap();
        let right = format!("Basic {}", BASE64.encode(format!("palantarr:{}", said.lines().next().unwrap())));
        let given = headers.get(header::AUTHORIZATION).is_some_and(|a| *a == *right);
        (!given).then(|| StatusCode::UNAUTHORIZED.into_response())
    }
}

/// As rclone says it: with what was asked, secrets and all.
fn failed((status, error): Failure, asked: &Value) -> Response {
    let said = json!({ "error": error, "input": asked, "status": status });
    (StatusCode::from_u16(status).unwrap(), Json(said)).into_response()
}

async fn called(
    State(rcd): State<Rcd>,
    At(what): At<String>,
    headers: HeaderMap,
    Json(asked): Json<Value>,
) -> Response {
    if let Some(no) = rcd.refuses(&headers) {
        return no;
    }
    let fails = {
        let mut kept = rcd.kept.lock().unwrap();
        kept.calls.push((what.clone(), asked.clone()));
        kept.fails.get(what.as_str()).copied()
    };
    if let Some((status, why)) = fails {
        return failed((status, why.to_owned()), &asked);
    }
    let answer = if what == "operations/copyurl" {
        copied(&rcd, &asked).await
    } else {
        rcd.kept.lock().unwrap().answer(&what, &asked)
    };
    answer.map_or_else(|e| failed(e, &asked), |v| Json(v).into_response())
}

/// Reads the file at its address, and keeps it only whole.
async fn copied(rcd: &Rcd, asked: &Value) -> Result<Value, Failure> {
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    let read = http.get(asked["url"].as_str().unwrap()).send().await.unwrap();
    assert!(read.status().is_success(), "{read:?}");
    let bytes = read.bytes().await.map_err(|_| (500, "unexpected EOF".to_owned()))?;
    let mut kept = rcd.kept.lock().unwrap();
    let (at, _) = kept.at(asked["fs"].as_str().unwrap(), asked["remote"].as_str().unwrap())?;
    kept.files.insert(at, bytes.to_vec());
    Ok(json!({}))
}

/// `/[<fs>]/<path>`: a file as it is.
async fn read(State(rcd): State<Rcd>, At(path): At<String>, headers: HeaderMap) -> Response {
    if let Some(no) = rcd.refuses(&headers) {
        return no;
    }
    let kept = rcd.kept.lock().unwrap();
    if let Some((status, why)) = kept.fails.get("read") {
        return failed((*status, (*why).to_owned()), &Value::Null);
    }
    let (fs, path) = path.strip_prefix('[').unwrap().split_once("]/").unwrap();
    let found = kept.at(fs, path).map(|(at, _)| kept.files.get(&at).cloned());
    let Ok(Some(bytes)) = found else { return failed((404, "object not found".into()), &Value::Null) };
    if !kept.cut {
        return bytes.into_response();
    }
    let half = Bytes::from(bytes[..bytes.len() / 2].to_vec());
    let parts = [Ok(half), Err(std::io::Error::other("the storage went away"))];
    // The first half is sent before the rest fails.
    let parts = futures::stream::iter(parts).then(|part| async {
        if part.is_err() {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        part
    });
    ([(header::CONTENT_LENGTH, bytes.len())], Body::from_stream(parts)).into_response()
}
