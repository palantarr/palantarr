//! Users' storage, opened: each a remote of rclone's under a name made for
//! it, forgotten when it's closed, or when nobody has used it for a while.

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use palantarr_sdk::{
    FileBytes, OwnStorage, StorageClosed, StorageKinds, StorageLink, StorageOpened, StoredFile, StoredFiles, listed,
    outbound::{Reach, resolve},
    runtime::{self, AssetStream, PluginError},
    sync::{Locked as _, RwLocked as _},
};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::{
    daemon::{Daemon, Near, reach, unguessable},
    kinds::{self, Remote},
    program, told,
};

/// How long one that nobody uses is kept.
const IDLE: Duration = Duration::from_secs(30 * 60);

/// A user's storage, open.
struct Opened {
    daemon: Arc<Daemon>,
    /// The remote's name, and the one that encrypts what goes in it.
    remotes: Vec<String>,
    /// What rclone opens.
    fs: String,
    /// The folder in it that's the storage's top: empty, or ending in `/`.
    within: String,
    link: StorageLink,
    /// What no error is to say.
    secrets: Vec<String>,
    used: Mutex<Instant>,
}

impl Opened {
    fn path(&self, path: &str) -> String {
        format!("{}{path}", self.within).trim_end_matches('/').to_owned()
    }

    fn told(&self, (_, said): (u16, String)) -> PluginError {
        told::failure(&said, &self.secrets)
    }

    /// Calls rclone's `what` for `path` of this one.
    async fn call(&self, what: &str, path: &str, more: Value) -> Result<Value, (u16, String)> {
        let mut params = json!({ "fs": self.fs, "remote": self.path(path) });
        if let (Some(params), Value::Object(more)) = (params.as_object_mut(), more) {
            params.extend(more);
        }
        self.daemon.call(what, &params).await
    }

    /// Forgets it, credentials and all.
    async fn forget(&self) {
        for name in &self.remotes {
            if let Err((_, error)) = self.daemon.call("config/delete", &json!({ "name": name })).await {
                tracing::warn!(%error, "a storage's remote wasn't forgotten");
            }
        }
    }
}

/// What rclone says is there.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Listed {
    path: String,
    size: i64,
    mod_time: Option<DateTime<Utc>>,
    #[serde(default)]
    is_dir: bool,
}

pub struct Storages {
    /// Where rclone is unpacked, and run from.
    folder: PathBuf,
    daemon: tokio::sync::Mutex<Option<Arc<Daemon>>>,
    open: Mutex<HashMap<String, Arc<Opened>>>,
    near: Near,
}

/// The hosts an admin lets users link on their own network.
fn near() -> HashSet<String> {
    let settings = runtime::settings();
    let hosts = listed(settings.str("localHosts").unwrap_or_default());
    hosts.into_iter().map(|h| h.trim_end_matches('.').to_lowercase()).collect()
}

impl Storages {
    pub fn unpacking_in(folder: PathBuf) -> Storages {
        Storages { folder, daemon: Default::default(), open: Mutex::default(), near: Near::default() }
    }

    /// rclone running, started if it isn't.
    async fn daemon(&self) -> Result<Arc<Daemon>, PluginError> {
        program::fetched().await?;
        *self.near.writing() = near();
        let mut kept = self.daemon.lock().await;
        if let Some(daemon) = kept.as_ref().filter(|d| d.running()) {
            return Ok(daemon.clone());
        }
        let rclone = program::unpacked(self.folder.clone()).await?;
        let daemon = Arc::new(Daemon::start(&rclone, self.near.clone()).await?);
        *kept = Some(daemon.clone());
        Ok(daemon)
    }

    fn of(&self, id: &str) -> Result<Arc<Opened>, PluginError> {
        let found = self.open.locked().get(id).cloned().filter(|o| o.daemon.running());
        let found = found.ok_or_else(|| PluginError::BadRequest("that storage isn't open: open it again".into()))?;
        *found.used.locked() = Instant::now();
        Ok(found)
    }

    /// Those nobody has used for a while, or whose rclone has ended.
    fn idle(&self) -> Vec<Arc<Opened>> {
        let past =
            |o: &Arc<Opened>| !o.daemon.running() || (Arc::strong_count(o) == 1 && o.used.locked().elapsed() > IDLE);
        self.open.locked().extract_if(|_, o| past(o)).map(|(_, o)| o).collect()
    }

    /// Whether `remote`'s host may be reached, and the address it's at.
    async fn vetted(&self, remote: &Remote) -> Result<Option<String>, PluginError> {
        let Some((host, port)) = &remote.host else { return Ok(None) };
        let far = reach(&self.near.reading(), host);
        let at = resolve(host, *port, far).await.map_err(|why| {
            let near = far == Reach::Public && why.contains("not allowed");
            PluginError::BadRequest(if near {
                format!("{host} is on this server's own network: an admin says which of those may be linked")
            } else {
                why
            })
        })?;
        Ok(at.iter().find(|a| a.is_ipv4()).or(at.first()).map(|a| match a.ip() {
            std::net::IpAddr::V4(ip) => ip.to_string(),
            std::net::IpAddr::V6(ip) => format!("[{ip}]"),
        }))
    }
}

/// Has rclone know a remote of `speaks` as `name`.
async fn known(
    daemon: &Daemon,
    (name, speaks): (&str, &str),
    options: &Value,
    obscured: bool,
) -> Result<(), (u16, String)> {
    let how = json!({ "nonInteractive": true, "obscure": !obscured, "noObscure": obscured });
    let made = json!({ "name": name, "type": speaks, "parameters": options, "opt": how });
    daemon.call("config/create", &made).await.map(drop)
}

/// The secrets of `link`, each as it's typed and as it's used.
fn secrets(link: &StorageLink, remote: &Remote) -> Vec<String> {
    let kinds = kinds::kinds();
    let fields = kinds.iter().filter(|k| k.id == link.kind).flat_map(|k| &k.fields);
    let typed = fields.filter(|f| f.kind == palantarr_sdk::SettingKind::Secret).filter_map(|f| link.text(&f.id));
    let token = remote.options.get("token").and_then(|t| serde_json::from_str::<Value>(t).ok());
    let tokens = ["access_token", "refresh_token"].map(|t| Some(token.as_ref()?[t].as_str()?.to_owned()));
    // A pasted remote's, each alone.
    let options = remote
        .options
        .iter()
        .filter(|(k, _)| ["pass", "secret", "token", "key"].iter().any(|w| k.contains(w)) && k.as_str() != "host_keys");
    typed.map(str::to_owned).chain(tokens.into_iter().flatten()).chain(options.map(|(_, v)| v.clone())).collect()
}

#[async_trait]
impl OwnStorage for Storages {
    async fn kinds(&self) -> Result<StorageKinds, PluginError> {
        Ok(StorageKinds { kinds: kinds::kinds(), not_ready: program::not_ready().await? })
    }

    async fn open(&self, link: StorageLink) -> Result<StorageOpened, PluginError> {
        let mut remote = kinds::remote(&link)?;
        let daemon = self.daemon().await?;
        for idle in self.idle() {
            idle.forget().await;
        }
        let at = self.vetted(&remote).await?;
        match remote.speaks.as_str() {
            // It goes round the proxy: it's given the address that was vetted.
            "smb" => remote.options.extend(at.map(|at| ("host".to_owned(), at))),
            "sftp" => drop(remote.options.insert("http_proxy".into(), daemon.proxy.clone())),
            _ => {}
        }
        let id = unguessable()?;
        let mut opened = Opened {
            secrets: secrets(&link, &remote),
            remotes: vec![id.clone()],
            fs: format!("{id}:{}", remote.top),
            within: if remote.within.is_empty() { String::new() } else { format!("{}/", remote.within) },
            used: Mutex::new(Instant::now()),
            daemon,
            link,
        };
        let begun = begin(&mut opened, &id, &remote).await;
        let opened = Arc::new(opened);
        if let Err(e) = begun {
            opened.forget().await;
            return Err(opened.told(e));
        }
        self.open.locked().insert(id.clone(), opened);
        Ok(StorageOpened { id })
    }

    async fn files(&self, id: &str, under: Option<&str>, depth: Option<u32>) -> Result<StoredFiles, PluginError> {
        let open = self.of(id)?;
        let deep = under.map_or(0, |u| u.split('/').count() as u32);
        let depth = depth.map(|d| d.saturating_sub(deep));
        if depth == Some(0) {
            return Ok(StoredFiles::default());
        }
        let how = json!({ "recurse": depth != Some(1), "filesOnly": true, "noMimeType": true });
        let config = depth.map_or_else(|| json!({}), |d| json!({ "MaxDepth": d }));
        let more = json!({ "opt": how, "_config": config });
        let listed = match open.call("operations/list", under.unwrap_or_default(), more).await {
            Ok(mut v) => serde_json::from_value::<Vec<Listed>>(v["list"].take()).map_err(PluginError::upstream)?,
            // No such folder yet.
            Err((404, _)) => vec![],
            Err(e) => return Err(open.told(e)),
        };
        let files = listed.into_iter().filter(|l| !l.is_dir).filter_map(|l| {
            let path = l.path.strip_prefix(&open.within)?.to_owned();
            Some(StoredFile { path, size: u64::try_from(l.size).ok()?, modified: l.mod_time })
        });
        Ok(StoredFiles { files: files.collect() })
    }

    async fn put(&self, id: &str, path: &str, bytes: FileBytes) -> Result<(), PluginError> {
        let open = self.of(id)?;
        let put = open.daemon.put(&open.fs, &open.path(path), bytes).await;
        *open.used.locked() = Instant::now();
        put.map_err(|e| open.told(e))
    }

    async fn get(&self, id: &str, path: &str) -> Result<AssetStream, PluginError> {
        let open = self.of(id)?;
        let mut r = open.daemon.file(&open.fs, &open.path(path)).await.map_err(|(status, said)| match status {
            404 => PluginError::BadRequest(format!("{path} isn't there")),
            _ => open.told((status, said)),
        })?;
        let total_size = r.content_length();
        let (tx, chunks) = mpsc::channel(2);
        tokio::spawn(async move {
            // Open for as long as it's read.
            let open = open;
            loop {
                let next = match r.chunk().await {
                    Ok(None) => break,
                    Ok(Some(chunk)) => Ok(chunk.to_vec()),
                    Err(e) => Err(open.told((0, e.without_url().to_string())).to_string()),
                };
                let ended = next.is_err();
                if tx.send(next).await.is_err() || ended {
                    break;
                }
            }
            *open.used.locked() = Instant::now();
        });
        Ok(AssetStream { total_size, chunks, ..AssetStream::default() })
    }

    async fn remove(&self, id: &str, path: &str) -> Result<(), PluginError> {
        let open = self.of(id)?;
        let found = open.call("operations/stat", path, json!({})).await;
        let is_dir = match &found {
            Ok(v) => v["item"]["IsDir"].as_bool(),
            // Nor the folder it's in.
            Err((404, _)) => None,
            Err(e) => return Err(open.told(e.clone())),
        };
        let removed = match is_dir {
            None => return Ok(()),
            Some(true) => open.call("operations/purge", path, json!({})).await,
            Some(false) => open.call("operations/deletefile", path, json!({})).await,
        };
        match removed {
            Ok(_) | Err((404, _)) => Ok(()),
            Err(e) => Err(open.told(e)),
        }
    }

    async fn close(&self, id: &str) -> Result<StorageClosed, PluginError> {
        let open = self.of(id)?;
        self.open.locked().remove(id);
        let now = open.daemon.call("config/get", &json!({ "name": id })).await;
        let now = now.ok().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
        open.forget().await;
        Ok(StorageClosed { changed: kinds::changed(&open.link, &now) })
    }
}

/// Has rclone know `remote` as `id`, reach it, and encrypt what goes in it
/// where that's asked for.
async fn begin(opened: &mut Opened, id: &str, remote: &Remote) -> Result<(), (u16, String)> {
    known(&opened.daemon, (id, &remote.speaks), &json!(remote.options), remote.obscured).await?;
    // What's wrong is said by itself, before anything is made of it.
    let reached = opened.call("operations/list", "", json!({ "opt": { "noMimeType": true } })).await;
    reached.map(drop).or_else(|e| if e.0 == 404 { Ok(()) } else { Err(e) })?;
    if let Some(password) = &remote.encrypt {
        let name = format!("{id}-encrypted");
        let of = if remote.within.is_empty() { opened.fs.clone() } else { format!("{}/{}", opened.fs, remote.within) };
        let options = json!({ "remote": of, "password": password });
        known(&opened.daemon, (&name, "crypt"), &options, false).await?;
        opened.fs = format!("{name}:");
        opened.within = String::new();
        opened.remotes.push(name);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_secret_of_a_link_is_known_as_one() {
        let token = json!({ "access_token": "tok-a", "refresh_token": "tok-r" }).to_string();
        let config = format!("[a]\ntype = box\nclient_secret = csec\ntoken = {token}");
        let values = [("config".to_owned(), json!(config)), ("encryptWith".to_owned(), json!("epass"))];
        let link = StorageLink { kind: "other".into(), values: values.into() };
        let secrets = secrets(&link, &kinds::remote(&link).unwrap());
        for secret in ["tok-a", "tok-r", "csec", "epass"] {
            assert!(secrets.iter().any(|s| s == secret), "{secret}");
        }
    }
}
