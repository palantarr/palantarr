//! Copies of a user's data in storage of their own, over rclone itself as
//! the server fetches it, against real servers of each protocol: made there,
//! and brought back to another server by someone with nothing but the
//! storage. On Linux alone, which is what the plugin's rclone runs on.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)] // Test support: a panic is the failure report.

#[path = "../../../crates/server/tests/common/mod.rs"]
mod common;

use std::time::Duration;

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use common::arcade::{ADA, GAMES, STATE, There, arcade, fetching, of};
use palantarr_e2e_integration::{ContainerSpec, DockerContainer, images, plugin};
use palantarr_sdk::testing::{TempDir, eventually_within};
use palantarr_server::file_sets::FileSets;
use palantarr_store::user_files::digest_of;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

const PLUGIN: &str = "rclone-integration";
const PASSWORD: &str = "right-pass-7Q";

/// A server with rclone's plugin on it, approved as an admin does, its users
/// let link `near`.
struct On {
    there: There,
    process: plugin::Process,
    /// Where the server keeps what it fetches.
    _kept: TempDir,
}

impl On {
    async fn start(near: &[&str]) -> On {
        let kept = TempDir::new("own-storage");
        let there = fetching(arcade(&GAMES), FileSets::keeping_in(kept.path())).await;
        let binary = tokio::task::spawn_blocking(|| plugin::build(PLUGIN)).await.unwrap();
        let on = On { process: plugin::Process::start(&binary, PLUGIN, &there.server.plugins), there, _kept: kept };
        on.until("it isn't approved", |v| v["offered"][0]["not_ready"].is_string()).await;
        let grant = format!("broker/grants/{PLUGIN}/fetches.rclone");
        let r = on.there.send(ADA, Method::PUT, &grant, Some(json!({ "approved": true }))).await;
        assert!(r.status().is_success(), "{}", r.text().await.unwrap());
        on.until("it's fetched", |v| v["offered"][0]["not_ready"].is_null()).await;
        let values = json!({ "values": { "localHosts": near.join(", ") } });
        let r = on.there.send(ADA, Method::PUT, &format!("plugins/{PLUGIN}/settings"), Some(values)).await;
        assert!(r.status().is_success(), "{}", r.text().await.unwrap());
        let http = reqwest::Client::new();
        let asked = http.post(format!("{}/v1/registration", on.process.url)).send().await.unwrap();
        assert!(asked.status().is_success());
        on
    }

    async fn until(&self, what: &str, is: impl Fn(&Value) -> bool) {
        let look = || self.there.get(ADA, "my-data/storage");
        let is = |v: &Value| v["offered"][0].is_object() && is(v);
        let said = eventually_within(Duration::from_secs(180), Duration::from_millis(500), look, is).await;
        assert!(is(&said), "never that {what}: {said}\n{}", self.process.logs());
    }

    /// Links storage, a server just started asked again while it isn't up.
    async fn link(&self, kind: &str, values: &Value) -> String {
        let body = json!({ "plugin": PLUGIN, "kind": kind, "values": values, "options": { "when": "asked" } });
        let link = || async {
            let r = self.there.send(ADA, Method::POST, "my-data/storage", Some(body.clone())).await;
            (r.status(), r.text().await.unwrap())
        };
        let linked = |(status, _): &(StatusCode, String)| *status == StatusCode::CREATED;
        let (status, said) = eventually_within(Duration::from_secs(60), Duration::from_secs(2), link, linked).await;
        assert_eq!(status, StatusCode::CREATED, "{kind}: {said}\n{}", self.process.logs());
        assert!(!said.contains(PASSWORD), "{said}");
        serde_json::from_str::<Value>(&said).unwrap()["id"].as_str().unwrap().to_owned()
    }

    async fn refused(&self, kind: &str, values: &Value) -> String {
        let body = json!({ "plugin": PLUGIN, "kind": kind, "values": values, "options": {} });
        let r = self.there.send(ADA, Method::POST, "my-data/storage", Some(body)).await;
        assert_eq!(r.status(), StatusCode::UNPROCESSABLE_ENTITY);
        r.json::<Value>().await.unwrap()["error"].as_str().unwrap().to_owned()
    }
}

fn with(values: &Value, more: &[(&str, Value)]) -> Value {
    let mut all = values.clone();
    all.as_object_mut().unwrap().extend(more.iter().map(|(k, v)| ((*k).to_owned(), v.clone())));
    all
}

/// A copy made to `values` by one server and read by another; then again,
/// encrypted. `list` names every file the storage has, itself asked.
async fn there_and_back(kind: &str, host: &str, values: &Value, list: impl Fn() -> String) {
    let old = On::start(&[host]).await;
    old.there.played().await;
    let id = old.link(kind, values).await;
    let made = old.there.copied(&id).await;
    assert!(made["failure"].is_null() && made["copied_at"].is_string(), "{kind}: {made}\n{}", old.process.logs());
    let names = list();
    assert!(names.contains("files/Micro City/Micro City.srm"), "{kind}, the save as its own file: {names}");
    old.there.write(ADA, "saves", "g1", &json!({ "data": BASE64.encode(b"LATER"), "title": "Micro City" }), 9).await;
    let made = old.there.copied(&id).await;
    assert!(made["failure"].is_null(), "{kind}: {made}");
    let whole = |names: &str| names.lines().filter(|n| n.ends_with("/palantarr.json")).count();
    assert_eq!(whole(&list()), 1, "{kind}: that day's earlier one is gone: {}", list());

    let new = On::start(&[host]).await;
    let id = new.link(kind, values).await;
    let copies = new.there.get(ADA, &format!("my-data/storage/{id}/copies")).await;
    let done = new.there.brought(&id, copies["copies"][0]["name"].as_str().unwrap()).await;
    assert_eq!((&done["line"], &done["waiting"]), (&json!("brought"), &json!([])), "{kind}: {done}");
    assert_eq!(new.there.doc(ADA, "saves", "g1").await.unwrap()["data"], BASE64.encode(b"LATER"), "{kind}");
    let state = new.there.store.user_file_part(of(ADA), &digest_of(STATE), 0, 100).await.unwrap();
    assert_eq!(state.as_deref(), Some(STATE), "{kind}");
    assert_eq!(new.there.get(ADA, "settings").await["theme"], "dusk", "{kind}");

    let hidden = with(values, &[("folder", json!("hidden")), ("encryptWith", json!("another-pass-8Z"))]);
    let hidden = if values["folder"].as_str().is_some_and(|f| f.contains('/')) {
        with(&hidden, &[("folder", json!("files/hidden"))])
    } else {
        hidden
    };
    let id = new.link(kind, &hidden).await;
    let r = new.there.send(ADA, Method::POST, &format!("my-data/storage/{id}/copy"), None).await;
    assert_eq!(r.status(), StatusCode::ACCEPTED);
    let copied = || async {
        let all = new.there.get(ADA, "my-data/storage").await;
        all["linked"].as_array().unwrap().iter().find(|l| l["id"] == json!(id)).cloned().unwrap()
    };
    let rested = |one: &Value| one["running"].is_null();
    let one = eventually_within(Duration::from_secs(60), Duration::from_millis(200), copied, rested).await;
    assert!(one["failure"].is_null() && one["copied_at"].is_string(), "{kind}, encrypted: {one}");
    let copies = new.there.get(ADA, &format!("my-data/storage/{id}/copies")).await;
    assert_eq!(copies["copies"].as_array().unwrap().len(), 1, "{kind}: {copies}");
    let names = list();
    let hidden: Vec<&str> = names.lines().filter(|n| n.contains("hidden/")).collect();
    assert!(!hidden.is_empty() && !hidden.iter().any(|n| n.contains("Micro") || n.contains("palantarr")), "{names}");
    let done = new.there.brought(&id, copies["copies"][0]["name"].as_str().unwrap()).await;
    assert_eq!(done["line"], "brought", "{kind}, encrypted: {done}");
    assert!(!new.process.logs().contains(PASSWORD) && !old.process.logs().contains(PASSWORD), "{kind}");
}

fn container(image: images::Image, port: u16, env: Vec<(&str, &str)>, args: Vec<&str>) -> DockerContainer {
    let spec = ContainerSpec { image, container_port: port, env, args, extra_docker_args: vec![], temp_dir: None };
    DockerContainer::start(spec)
}

fn found(c: &DockerContainer, folder: &str) -> String {
    c.exec(&["find", folder, "-type", "f"]).unwrap()
}

#[tokio::test]
async fn webdav() {
    let conf = r#"mkdir -p /dav /var/lock/dav && chown www-data /dav /var/lock/dav && cat > /tmp/dav.conf <<'END'
LoadModule dav_module modules/mod_dav.so
LoadModule dav_fs_module modules/mod_dav_fs.so
DavLockDB /var/lock/dav/db
Alias /dav /dav
<Directory /dav>
  Dav On
  AuthType Basic
  AuthName dav
  AuthUserFile /tmp/users
  Require valid-user
</Directory>
END
echo 'Include /tmp/dav.conf' >> conf/httpd.conf && htpasswd -bc /tmp/users ada "$1" && exec httpd-foreground"#;
    let c = container(images::HTTPD, 80, vec![], vec!["sh", "-c", conf, "sh", PASSWORD]);
    let ip = c.bridge_ip();
    let values = json!({ "url": format!("http://{ip}/dav"), "user": "ada", "password": PASSWORD, "folder": "mine" });
    there_and_back("webdav", &ip, &values, || found(&c, "/dav")).await;
}

#[tokio::test]
async fn s3() {
    let env = vec![("ROOT_ACCESS_KEY", "adakey"), ("ROOT_SECRET_KEY", PASSWORD)];
    let c = container(images::VERSITYGW, 7070, env, vec!["posix", "/tmp"]);
    c.exec(&["mkdir", "/tmp/shelf"]).unwrap();
    let ip = c.bridge_ip();
    let values = json!({
        "endpoint": format!("http://{ip}:7070"), "region": "us-east-1", "bucket": "shelf",
        "accessKey": "adakey", "secretKey": PASSWORD, "folder": "mine",
    });
    there_and_back("s3", &ip, &values, || found(&c, "/tmp/shelf")).await;
}

#[tokio::test]
async fn smb() {
    let user = format!("ada;{PASSWORD}");
    // Without its recycle bin.
    let c = container(images::SAMBA, 445, vec![], vec!["-r", "-u", &user, "-s", "files;/share;yes;no;no;ada"]);
    c.exec(&["mkdir", "-p", "-m", "777", "/share"]).unwrap();
    let ip = c.bridge_ip();
    let values = json!({ "host": ip, "share": "files", "user": "ada", "password": PASSWORD, "folder": "mine" });
    there_and_back("smb", &ip, &values, || found(&c, "/share")).await;
}

#[tokio::test]
async fn sftp_and_what_is_refused() {
    let user = format!("ada:{PASSWORD}:1001::files");
    let c = container(images::SFTP, 22, vec![], vec![&user]);
    let ip = c.bridge_ip();
    let values = json!({ "host": ip, "user": "ada", "password": PASSWORD, "folder": "files/mine" });
    there_and_back("sftp", &ip, &values, || found(&c, "/home/ada/files")).await;

    // Its key, kept as it was first shown: another's is refused.
    let on = On::start(&[&ip]).await;
    let id = on.link("sftp", &values).await;
    let kept = on.there.rested().await["values"]["hostKey"].as_str().unwrap().to_owned();
    assert!(kept.contains("AAAA"), "{kept}");
    c.exec(&["sh", "-c", "rm /etc/ssh/ssh_host_* && ssh-keygen -q -t ed25519 -N '' -f /etc/ssh/ssh_host_ed25519_key"])
        .unwrap();
    c.exec(&["sh", "-c", "sed -i '/ssh_host_rsa/d' /etc/ssh/sshd_config; kill -HUP 1 || pkill -HUP -o sshd"]).unwrap();
    let another = || on.there.copied(&id);
    let refused = |one: &Value| one["failure"]["refused"] == json!(true);
    let one = eventually_within(Duration::from_secs(60), Duration::from_secs(1), another, refused).await;
    assert!(one["failure"]["error"].as_str().is_some_and(|e| e.contains("another key")), "{one}");

    let why = on.refused("sftp", &with(&values, &[("password", json!("wrong-pass"))])).await;
    assert!(why.contains("refused the sign-in") && !why.contains("wrong-pass"), "{why}");
    // This machine, and one's own network where no admin named the host.
    for host in ["127.0.0.1", "localhost", "169.254.169.254", "10.9.8.7"] {
        let why = on.refused("sftp", &with(&values, &[("host", json!(host))])).await;
        assert!(why.contains("own network"), "{host}: {why}");
        let url = json!({ "url": format!("http://{host}/"), "folder": "x" });
        assert!(on.refused("webdav", &url).await.contains("own network"), "{host}");
    }
}
