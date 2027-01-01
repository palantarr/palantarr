//! rclone running: one process, called on this machine alone with a
//! password made for it, which keeps nothing on disk. What it reaches, it
//! reaches through this plugin's proxy ([`Egress`]).

use std::{
    collections::{HashMap, HashSet},
    net::{Ipv4Addr, SocketAddr},
    path::Path,
    process::Stdio,
    sync::{Arc, Mutex, RwLock},
    time::Duration,
};

use palantarr_sdk::{
    FileBytes,
    outbound::{Egress, Reach},
    runtime::PluginError,
    sync::{Locked as _, RwLocked as _},
};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader, Lines},
    net::{TcpListener, TcpStream},
    process::{Child, Command},
};

/// Its name for the only user there is.
const USER: &str = "palantarr";
/// How long it has to start.
const STARTS: Duration = Duration::from_secs(20);
/// What it says once it answers, and where.
const SERVING: &str = "Serving remote control on http://";
/// Its options: nothing kept on disk, no more memory than a copy needs.
const OPTIONS: [&str; 13] = [
    "rcd",
    "--config=",
    "--rc-addr=127.0.0.1:0",
    "--rc-serve",
    "--ask-password=false",
    "--contimeout=20s",
    "--timeout=2m",
    "--low-level-retries=3",
    "--retries=1",
    "--transfers=2",
    "--checkers=4",
    "--buffer-size=1M",
    "--multi-thread-streams=0",
];
/// The memory Go keeps itself to.
const MEMORY: &str = "192MiB";
/// The most of an error's body that's read.
const SAID_MAX: usize = 64 << 10;

/// The hosts of people's own networks that users may link, as typed.
pub type Near = Arc<RwLock<HashSet<String>>>;

/// How far a storage at `host` may be: the public internet, or an admin's
/// own network where they named it.
pub fn reach(near: &HashSet<String>, host: &str) -> Reach {
    let host = host.trim_start_matches('[').trim_end_matches(']').trim_end_matches('.').to_lowercase();
    if near.contains(&host) { Reach::Network } else { Reach::Public }
}

/// 16 random bytes.
fn random() -> Result<[u8; 16], PluginError> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(PluginError::upstream)?;
    Ok(bytes)
}

/// A name no one could guess.
pub fn unguessable() -> Result<String, PluginError> {
    random().map(hex::encode)
}

pub struct Daemon {
    http: reqwest::Client,
    /// `http://127.0.0.1:<port>`.
    at: String,
    password: String,
    /// Killed with this.
    child: Mutex<Child>,
    /// The proxy's address, for what doesn't take rclone's own option.
    pub proxy: String,
    _egress: Egress,
    source: Source,
}

impl Daemon {
    /// Starts the `rclone` there.
    pub async fn start(rclone: &Path, near: Near) -> Result<Daemon, PluginError> {
        let source = Source::start().await?;
        let ours = source.at.ip().to_string();
        // Its own files come from an address of this machine only we know.
        let judge = move |host: &str| if host == ours { Reach::Upstream } else { reach(&near.reading(), host) };
        let egress = Egress::judging(judge).await.map_err(PluginError::upstream)?;
        let password = unguessable()?;
        let mut child = Command::new(rclone)
            .args(OPTIONS)
            .arg(format!("--http-proxy={}", egress.url()))
            .env_clear()
            .envs([("RCLONE_RC_USER", USER), ("RCLONE_RC_PASS", &password), ("GOMEMLIMIT", MEMORY), ("HOME", "/tmp")])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| PluginError::Upstream(format!("rclone can't be started: {e}")))?;
        let at = serving(&mut child).await?;
        let http = reqwest::Client::builder().no_proxy().build().map_err(PluginError::upstream)?;
        let proxy = egress.url().to_owned();
        Ok(Daemon { http, at, password, child: Mutex::new(child), proxy, _egress: egress, source })
    }

    pub fn running(&self) -> bool {
        matches!(self.child.locked().try_wait(), Ok(None))
    }

    /// Calls its `what` with `params`: what it answers, or its status and
    /// what it said.
    pub async fn call(&self, what: &str, params: &Value) -> Result<Value, (u16, String)> {
        let req = self.http.post(format!("{}/{what}", self.at)).json(params);
        let r = self.sent(req).await?;
        r.json().await.map_err(|e| (0, e.without_url().to_string()))
    }

    /// The file at `path` of the remote opened as `fs`, as it comes.
    pub async fn file(&self, fs: &str, path: &str) -> Result<reqwest::Response, (u16, String)> {
        let gone = |()| (0, "its address can't be made".to_owned());
        let mut url = url::Url::parse(&self.at).map_err(|_| gone(()))?;
        url.path_segments_mut().map_err(gone)?.push(&format!("[{fs}]")).extend(path.split('/'));
        self.sent(self.http.get(url)).await
    }

    async fn sent(&self, req: reqwest::RequestBuilder) -> Result<reqwest::Response, (u16, String)> {
        let sent = req.basic_auth(USER, Some(&self.password)).send().await;
        let mut r = sent.map_err(|e| (0, format!("rclone didn't answer: {}", e.without_url())))?;
        if r.status().is_success() {
            return Ok(r);
        }
        let mut said = vec![];
        while let Ok(Some(chunk)) = r.chunk().await {
            said.extend_from_slice(&chunk);
            if said.len() > SAID_MAX {
                break;
            }
        }
        // Its answer has what it was asked too, secrets and all: only why.
        let why = serde_json::from_slice::<Value>(&said).ok().and_then(|v| Some(v["error"].as_str()?.to_owned()));
        Err((r.status().as_u16(), why.unwrap_or_else(|| "rclone failed without saying why".into())))
    }

    /// Puts `bytes` at `path` of the remote opened as `fs`.
    pub async fn put(&self, fs: &str, path: &str, bytes: FileBytes) -> Result<(), (u16, String)> {
        let given = self.source.give(bytes).map_err(|e| (0, e.to_string()))?;
        let copied = json!({ "fs": fs, "remote": path, "url": given.url, "autoFilename": false });
        self.call("operations/copyurl", &copied).await.map(drop)
    }
}

/// Where `child` says it answers; what else it says is dropped, as it names
/// users' files.
async fn serving(child: &mut Child) -> Result<String, PluginError> {
    let said = child.stderr.take().ok_or_else(|| PluginError::Upstream("rclone says nothing".into()))?;
    let mut lines = BufReader::new(said).lines();
    let at = served_at(&mut lines, STARTS).await.map_err(PluginError::Upstream)?;
    tokio::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });
    Ok(at)
}

/// The address rclone's `lines` say it answers at, or why there's none
/// `within` that long.
async fn served_at(lines: &mut Lines<impl AsyncBufRead + Unpin>, within: Duration) -> Result<String, String> {
    let found = async {
        while let Ok(Some(line)) = lines.next_line().await {
            if let Some((_, at)) = line.split_once(SERVING) {
                return Some(format!("http://{}", at.trim_end_matches('/')));
            }
            tracing::debug!("rclone: {line}");
        }
        None
    };
    match tokio::time::timeout(within, found).await {
        Ok(at) => at.ok_or_else(|| "rclone stopped as it started".into()),
        Err(_) => Err(format!("rclone didn't say where it answers in {} s", within.as_secs())),
    }
}

/// What's waiting to be read, by the path it's at.
type Waiting = Arc<Mutex<HashMap<String, FileBytes>>>;

/// Where rclone reads what it's to put somewhere: each file once, at an
/// address made for it, on one of this machine's own loopback addresses
/// that nobody is told of.
struct Source {
    at: SocketAddr,
    waiting: Waiting,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Source {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// A file's address, forgotten with this.
struct Given<'a> {
    url: String,
    path: String,
    of: &'a Source,
}

impl Drop for Given<'_> {
    fn drop(&mut self) {
        self.of.waiting.locked().remove(&self.path);
    }
}

impl Source {
    async fn start() -> Result<Source, PluginError> {
        let [a, b, c, ..] = random()?;
        let ip = if cfg!(any(target_os = "linux", windows)) {
            Ipv4Addr::new(127, a.max(1), b, c.clamp(1, 254))
        } else {
            Ipv4Addr::LOCALHOST
        };
        let listener = TcpListener::bind((ip, 0)).await.map_err(PluginError::upstream)?;
        let at = listener.local_addr().map_err(PluginError::upstream)?;
        let waiting = Waiting::default();
        let kept = waiting.clone();
        let task = tokio::spawn(async move {
            while let Ok((client, _)) = listener.accept().await {
                let kept = kept.clone();
                tokio::spawn(async move {
                    if let Err(e) = send(client, &kept).await {
                        tracing::debug!("a file wasn't read whole: {e}");
                    }
                });
            }
        });
        Ok(Source { at, waiting, task })
    }

    fn give(&self, bytes: FileBytes) -> Result<Given<'_>, PluginError> {
        let path = format!("/{}", unguessable()?);
        self.waiting.locked().insert(path.clone(), bytes);
        Ok(Given { url: format!("http://{}{path}", self.at), path, of: self })
    }
}

/// Answers `client` with the file it asks for, whole or cut short: rclone
/// keeps none that's shorter than it was said to be.
async fn send(mut client: TcpStream, waiting: &Waiting) -> std::io::Result<()> {
    let mut head = vec![];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        if head.len() > SAID_MAX || client.read_buf(&mut head).await? == 0 {
            return Ok(());
        }
    }
    let head = String::from_utf8_lossy(&head).into_owned();
    let path = head.strip_prefix("GET ").and_then(|h| h.split(' ').next()).unwrap_or_default();
    let found = waiting.locked().remove(path);
    let Some(mut file) = found else {
        return client.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
    };
    let said = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        file.size
    );
    client.write_all(said.as_bytes()).await?;
    while let Some(chunk) = file.chunks.recv().await {
        client.write_all(&chunk.map_err(std::io::Error::other)?).await?;
    }
    client.shutdown().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn an_rclone_that_doesnt_start_says_whether_it_stopped_or_was_silent() {
        let soon = Duration::from_millis(50);
        let said = |text: &'static [u8]| BufReader::new(text).lines();
        let at =
            served_at(&mut said(b"NOTICE: x\nNOTICE: Serving remote control on http://127.0.0.1:9/\n"), soon).await;
        assert_eq!(at.unwrap(), "http://127.0.0.1:9");
        let stopped = served_at(&mut said(b"unknown flag\n"), soon).await.unwrap_err();
        assert!(stopped.contains("stopped as it started"), "{stopped}");
        let (_held, silent) = tokio::io::duplex(8);
        let silent = served_at(&mut BufReader::new(silent).lines(), soon).await.unwrap_err();
        assert!(silent.contains("didn't say where it answers"), "{silent}");
    }

    #[test]
    fn a_host_of_ones_own_network_is_reached_where_an_admin_named_it() {
        let near = HashSet::from(["nas.example".to_owned(), "fd00::5".to_owned()]);
        for named in ["nas.example", "NAS.example.", "[fd00::5]"] {
            assert_eq!(reach(&near, named), Reach::Network, "{named}");
        }
        assert_eq!(reach(&near, "files.example"), Reach::Public);
    }

    #[tokio::test]
    async fn a_file_is_read_once_at_an_address_of_its_own() {
        let source = Source::start().await.unwrap();
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let of = |parts: &[&str], size| {
            let (tx, chunks) = tokio::sync::mpsc::channel(4);
            parts.iter().for_each(|p| tx.try_send(Ok(p.as_bytes().to_vec())).unwrap());
            FileBytes { size, chunks }
        };
        let given = source.give(of(&["ab", "c"], 3)).unwrap();
        assert_eq!(http.get(&given.url).send().await.unwrap().text().await.unwrap(), "abc");
        assert_eq!(http.get(&given.url).send().await.unwrap().status(), 404, "once");

        let short = source.give(of(&["ab"], 3)).unwrap();
        assert!(http.get(&short.url).send().await.unwrap().text().await.is_err(), "cut short, and said so");
        drop(source.give(of(&["ab"], 2)).unwrap());
        assert!(source.waiting.locked().is_empty(), "none is left behind");
    }
}
