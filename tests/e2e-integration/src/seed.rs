//! Upstreams seeded with some real data, through their own APIs: what the
//! live suites test against, and what `tools/record-upstream.sh` records the
//! plugins' corpora from (`tests/upstream_seed.rs`).

use std::{path::Path, time::Duration};

use palantarr_sdk::testing::eventually_within;
use serde_json::{Value, json};

use crate::{
    BootedQBittorrent, BootedSeerr, BootstrappedMediaServer, ContainerSpec, DockerContainer, boot_qbittorrent,
    boot_seerr, bootstrap_emby, bootstrap_jellyfin,
};

/// A seeded upstream: its containers (the first the upstream, any others
/// what it needs), what a plugin signs in to it with, and any values it made
/// up that a plugin is configured with.
pub struct Seeded {
    pub containers: Vec<DockerContainer>,
    pub secret: String,
    pub named: Vec<(&'static str, String)>,
}

impl Seeded {
    fn new(containers: Vec<DockerContainer>, secret: &str) -> Self {
        Seeded { containers, secret: secret.to_owned(), named: vec![] }
    }

    fn named(mut self, name: &'static str, value: String) -> Self {
        self.named.push((name, value));
        self
    }

    /// Where the upstream is reached.
    pub fn url(&self) -> &str {
        &self.containers[0].base_url
    }

    /// The upstream's own container.
    pub fn container(&self) -> &DockerContainer {
        &self.containers[0]
    }

    /// A value it made up, by name.
    pub fn value(&self, name: &str) -> &str {
        self.named.iter().find(|(n, _)| *n == name).map(|(_, v)| v.as_str()).unwrap_or_else(|| panic!("no {name}"))
    }
}

const KEY: &str = "0123456789abcdef0123456789abcdef";

/// An *arr's API, as the seed talks to it.
struct Api {
    base: String,
    http: reqwest::Client,
}

impl Api {
    async fn get(&self, path: &str) -> Value {
        let r = self.http.get(format!("{}{path}", self.base)).header("X-Api-Key", KEY).send().await.unwrap();
        let status = r.status();
        let body = r.text().await.unwrap();
        assert!(status.is_success(), "GET {path}: {status}: {body}");
        serde_json::from_str(&body).unwrap()
    }

    async fn send(&self, method: reqwest::Method, path: &str, body: &Value) -> Value {
        let r = self
            .http
            .request(method.clone(), format!("{}{path}", self.base))
            .header("X-Api-Key", KEY)
            .json(body)
            .send()
            .await
            .unwrap();
        let status = r.status();
        let text = r.text().await.unwrap();
        assert!(status.is_success(), "{method} {path}: {status}: {text}");
        serde_json::from_str(&text).unwrap_or(Value::Null)
    }

    async fn post(&self, path: &str, body: Value) -> Value {
        self.send(reqwest::Method::POST, path, &body).await
    }

    /// Waits until `GET path` answers what `done` accepts.
    async fn until(&self, path: &str, timeout: Duration, done: impl Fn(&Value) -> bool) -> Value {
        let v = eventually_within(timeout, Duration::from_secs(2), || self.get(path), &done).await;
        assert!(done(&v), "GET {path} never got there: {v}");
        v
    }
}

fn len(v: &Value) -> usize {
    v.as_array().map_or(0, Vec::len)
}

/// Starts `image` with its API key set (`<PREFIX>__AUTH__APIKEY`), and waits
/// for its API.
async fn start(image: crate::images::Image, port: u16, prefix: &str, api: &str) -> (DockerContainer, Api) {
    let key_var = format!("{prefix}__AUTH__APIKEY");
    let auth_var = format!("{prefix}__AUTH__METHOD");
    let container = DockerContainer::start(ContainerSpec {
        image,
        container_port: port,
        env: vec![("PUID", "1000"), ("PGID", "1000"), ("TZ", "UTC"), (&key_var, KEY), (&auth_var, "External")],
        args: vec![],
        extra_docker_args: vec![],
        temp_dir: None,
    });
    container.wait_http("/ping", Duration::from_secs(120), |s| s == 200).await;
    let api = Api { base: format!("{}{api}", container.base_url), http: reqwest::Client::new() };
    api.until("/system/status", Duration::from_secs(60), |v| v["version"].is_string()).await;
    (container, api)
}

/// A folder in the container the *arr (user 1000) can write to.
fn folder(c: &DockerContainer, path: &str) {
    c.exec(&["sh", "-c", &format!("mkdir -p '{path}' && chown -R 1000:1000 '{path}'")]).unwrap();
}

/// Lets the *arr finish what adding started (refreshing an artist adds its
/// albums one by one), then has it check its health, which a fresh one does
/// only on its schedule: with no indexer or download client, it says so.
async fn checked(api: &Api) {
    let idle = |v: &Value| {
        v.as_array().unwrap().iter().all(|c| matches!(c["status"].as_str(), Some("completed" | "failed" | "aborted")))
    };
    api.until("/command", Duration::from_secs(300), idle).await;
    // A check asked for too soon after start can come back empty: asked
    // again until it says something.
    let check = || async {
        api.post("/command", json!({ "name": "CheckHealth" })).await;
        api.until("/command", Duration::from_secs(300), idle).await;
        api.get("/health").await
    };
    let health = eventually_within(Duration::from_secs(300), Duration::from_secs(10), check, |h| len(h) > 0).await;
    assert!(len(&health) > 0, "its health never said anything");
}

/// Two films (The Matrix; Night of the Living Dead, tagged), a root folder.
pub async fn radarr() -> Seeded {
    let (c, api) = start(crate::images::RADARR, 7878, "RADARR", "/api/v3").await;
    folder(&c, "/movies");
    api.post("/rootfolder", json!({ "path": "/movies" })).await;
    let tag = api.post("/tag", json!({ "label": "classics" })).await;
    for (tmdb, tags) in [(603, json!([])), (10331, json!([tag["id"]]))] {
        let mut film = api.get(&format!("/movie/lookup/tmdb?tmdbId={tmdb}")).await;
        let body = film.as_object_mut().unwrap();
        body.insert("qualityProfileId".into(), json!(1));
        body.insert("rootFolderPath".into(), json!("/movies"));
        body.insert("monitored".into(), json!(true));
        body.insert("tags".into(), tags);
        body.insert("addOptions".into(), json!({ "searchForMovie": false }));
        api.post("/movie", film).await;
    }
    api.until("/movie", Duration::from_secs(60), |v| len(v) == 2).await;
    checked(&api).await;
    Seeded::new(vec![c], KEY)
}

/// Radarr's films, The Matrix with a file and no subtitles, wanted in
/// English.
pub async fn bazarr() -> Seeded {
    let radarr = radarr().await;
    let api = Api { base: format!("{}/api/v3", radarr.url()), http: reqwest::Client::new() };
    let video = generated_video("The.Matrix.1999.1080p.mkv");
    // Where Radarr keeps it, and where Bazarr, sharing its storage, finds it.
    let dir = "/movies/The Matrix (1999)";
    let r = &radarr.containers[0];
    placed(r, &video, dir);
    let matrix = api.get("/movie?tmdbId=603").await[0].clone();
    manually_imported(&api, dir, &format!("movieId={}", matrix["id"]), |file| {
        assert!(len(&file["rejections"]) == 0, "Radarr won't take it: {}", file["rejections"]);
        json!({ "path": file["path"], "movieId": matrix["id"], "quality": file["quality"],
            "languages": file["languages"], "releaseGroup": "" })
    })
    .await;
    api.until(&format!("/movie/{}", matrix["id"]), Duration::from_secs(120), |m| m["hasFile"] == true).await;

    let c = DockerContainer::start(ContainerSpec {
        image: crate::images::BAZARR,
        container_port: 6767,
        env: vec![("PUID", "1000"), ("PGID", "1000"), ("TZ", "UTC")],
        args: vec![],
        extra_docker_args: vec![],
        temp_dir: None,
    });
    c.wait_http("/", Duration::from_secs(90), |s| s == 200 || s == 302 || s == 401).await;
    placed(&c, &video, dir);
    discarded(&video);
    let written = || async { c.exec(&["cat", "/config/config/config.yaml"]).ok().as_deref().and_then(bazarr_api_key) };
    let key = eventually_within(Duration::from_secs(60), Duration::from_millis(500), written, Option::is_some)
        .await
        .expect("Bazarr never wrote its API key");
    wanting_subtitles(&c, &key, r.bridge_ip()).await;
    let Seeded { containers, .. } = radarr;
    Seeded::new(std::iter::once(c).chain(containers).collect(), &key)
}

/// A long, tiny generated video with a silent soundtrack (long, so it isn't
/// taken for a sample; with sound, as a file without is refused), named
/// `name`, in a folder of its own.
fn generated_video(name: &str) -> std::path::PathBuf {
    let args = "-f lavfi -i color=c=black:s=16x16:r=1:d=1500 -f lavfi -i anullsrc=r=8000:cl=mono -t 1500 \
                -c:v libx264 -preset ultrafast -c:a aac -b:a 8k";
    generated(name, args, &[])
}

/// `name`, made by ffmpeg from `args` (its inputs and encoding, split at
/// spaces) and tagged with `tags` (`key=value`), in a folder of its own.
fn generated(name: &str, args: &str, tags: &[&str]) -> std::path::PathBuf {
    let file = scratch(name);
    let dir = file.parent().expect("a scratch file is in a folder of its own");
    let made = std::process::Command::new("docker")
        .args(["run", "--rm", "-v", &format!("{}:/out", dir.display()), crate::images::FFMPEG.as_str()])
        .args(["-loglevel", "error"])
        .args(args.split_whitespace())
        .args(tags.iter().flat_map(|t| ["-metadata", t]))
        .arg(format!("/out/{name}"))
        .output()
        .unwrap();
    assert!(made.status.success(), "making {name}: {}", String::from_utf8_lossy(&made.stderr));
    file
}

/// Where the seed makes a file `name`: in a folder of its own.
fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("palantarr-seed-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

/// A [`scratch`] file gone, with its folder.
fn discarded(file: &Path) {
    let _ = std::fs::remove_dir_all(file.parent().expect("a scratch file is in a folder of its own"));
}

/// `file` copied into `dir` in `c`, both the *arr's (user 1000).
fn placed(c: &DockerContainer, file: &Path, dir: &str) {
    folder(c, dir);
    let copied = std::process::Command::new("docker")
        .args(["cp", &file.display().to_string(), &format!("{}:{dir}/", c.id)])
        .status();
    assert!(copied.unwrap().success(), "copying {} in", file.display());
    folder(c, dir);
}

/// The *arr's import of the file it finds in `dir`, where it lies, for what
/// `of` names (`movieId=1`): `entry` makes the import's entry from what it
/// found, and says if it won't do.
async fn manually_imported(api: &Api, dir: &str, of: &str, entry: impl FnOnce(&Value) -> Value) {
    let folder = dir.replace(' ', "%20");
    let found = api.get(&format!("/manualimport?folder={folder}&{of}&filterExistingFiles=false")).await;
    let file = found.as_array().and_then(|f| f.first()).unwrap_or_else(|| panic!("no file found in {dir}: {found}"));
    let import =
        json!({ "name": "ManualImport", "importMode": "auto", "replaceExistingFiles": false, "files": [entry(file)] });
    api.post("/command", import).await;
}

/// Bazarr told of Radarr at `ip`, wanting English, until it wants the film's
/// subtitles.
async fn wanting_subtitles(c: &DockerContainer, key: &str, ip: String) {
    let http = reqwest::Client::new();
    let base = c.base_url.clone();
    // Settings saved once its API answers, not just its page: saved sooner, they were refused (406).
    let status = || async {
        http.get(format!("{base}/api/system/status"))
            .header("X-API-KEY", key)
            .send()
            .await
            .is_ok_and(|r| r.status().is_success())
    };
    let answered = eventually_within(Duration::from_secs(60), Duration::from_millis(500), status, |up| *up).await;
    assert!(answered, "Bazarr's API never answered");
    let profile = json!([{ "profileId": 1, "name": "English", "cutoff": null, "mustContain": [], "mustNotContain": [],
        "originalFormat": false,
        "items": [{ "id": 1, "language": "en", "audio_exclude": "False", "audio_only_include": "False", "hi": "False", "forced": "False" }] }]);
    let settings = [
        ("languages-enabled", "en".to_owned()),
        ("languages-profiles", profile.to_string()),
        ("settings-general-movie_default_enabled", "true".into()),
        ("settings-general-movie_default_profile", "1".into()),
        ("settings-general-use_radarr", "true".into()),
        ("settings-radarr-ip", ip),
        ("settings-radarr-port", "7878".into()),
        ("settings-radarr-apikey", KEY.into()),
    ];
    let r =
        http.post(format!("{base}/api/system/settings")).header("X-API-KEY", key).form(&settings).send().await.unwrap();
    let status = r.status();
    assert!(status.is_success(), "Bazarr's settings: {status}: {}", r.text().await.unwrap());
    let synced = || async {
        let sync = [("taskid", "update_movies")];
        http.post(format!("{base}/api/system/tasks")).header("X-API-KEY", key).form(&sync).send().await.unwrap();
        // Its subtitles (none) are looked for on disk.
        let scan = [("radarrid", "1"), ("action", "scan-disk")];
        http.patch(format!("{base}/api/movies")).header("X-API-KEY", key).form(&scan).send().await.unwrap();
        tokio::time::sleep(Duration::from_secs(3)).await;
        let wanted = http.get(format!("{base}/api/movies/wanted?start=0&length=10")).header("X-API-KEY", key);
        wanted.send().await.unwrap().json::<Value>().await.unwrap()
    };
    let wanted = eventually_within(Duration::from_secs(180), Duration::ZERO, synced, |w| len(&w["data"]) == 1).await;
    if len(&wanted["data"]) != 1 {
        let movies = http.get(format!("{base}/api/movies")).header("X-API-KEY", key).send().await.unwrap();
        panic!("nothing wanted: {wanted}\nits films: {}\n{}", movies.text().await.unwrap(), c.logs());
    }
}

/// Bazarr's API key, from its `config.yaml`'s `auth` section.
pub fn bazarr_api_key(yaml: &str) -> Option<String> {
    let mut in_auth = false;
    for line in yaml.lines() {
        let trimmed = line.trim();
        if !line.starts_with(' ') && !line.starts_with('\t') {
            in_auth = trimmed == "auth:";
            continue;
        }
        if in_auth && let Some(rest) = trimmed.strip_prefix("apikey:") {
            let key = rest.trim().trim_matches('"').trim_matches('\'');
            if !key.is_empty() {
                return Some(key.to_owned());
            }
        }
    }
    None
}

/// Comicarr's login (its search, upcoming lists and adds need a session).
pub const COMICARR_LOGIN: (&str, &str) = ("admin", "TestPassword123!");

/// Comicarr with its API on, and a manga (Yotsuba&!) added through its API:
/// from MangaDex, which needs no key, where comics come from ComicVine, which
/// does.
pub async fn comicarr() -> Seeded {
    let (user, password) = COMICARR_LOGIN;
    let config = std::env::temp_dir().join(format!("palantarr-comicarr-seed-{}", std::process::id()));
    std::fs::create_dir_all(config.join("comicarr")).unwrap();
    std::fs::write(
        config.join("comicarr/config.ini"),
        format!("[Interface]\nhttp_username = {user}\nhttp_password = {password}\n\n[API]\napi_enabled = True\napi_key = {KEY}\n"),
    )
    .unwrap();
    let c = DockerContainer::start(ContainerSpec {
        image: crate::images::COMICARR,
        container_port: 8090,
        env: vec![("PUID", "1000"), ("PGID", "1000"), ("TZ", "UTC")],
        args: vec![],
        extra_docker_args: vec!["-v".into(), format!("{}:/config", config.display())],
        temp_dir: Some(config),
    });
    c.wait_http("/", Duration::from_secs(90), |s| s == 200).await;
    let http = reqwest::Client::new();
    let base = c.base_url.clone();
    let frontend = ("X-Requested-With", "ComicarrFrontend");
    let login = json!({ "username": user, "password": password, "remember": true });
    let r =
        http.post(format!("{base}/api/auth/login")).header(frontend.0, frontend.1).json(&login).send().await.unwrap();
    assert!(r.status().is_success(), "signing in: {}", r.status());
    let session = r
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok()?.split(';').next())
        .find(|pair| pair.starts_with("comicarr_session="))
        .expect("a session")
        .to_owned();
    let yotsuba = json!({ "id": "md-58be6aa6-06cb-4ca5-bd20-f1392ce451fb" });
    let r = http
        .post(format!("{base}/api/series"))
        .header("cookie", &session)
        .header(frontend.0, frontend.1)
        .json(&yotsuba)
        .send()
        .await
        .unwrap();
    let status = r.status();
    assert!(status.is_success(), "adding Yotsuba&!: {status}: {}", r.text().await.unwrap());
    // Added in the background.
    let comics = || async {
        http.get(format!("{base}/api/comics")).header("X-Api-Key", KEY).send().await.unwrap().json().await.unwrap()
    };
    let comics: Value =
        eventually_within(Duration::from_secs(120), Duration::from_secs(2), comics, |c| len(c) == 1).await;
    assert!(len(&comics) == 1, "never added: {comics}\n{}", c.logs());
    Seeded::new(vec![c], KEY)
}

/// A MariaDB with a database and a user of `name`, password `<name>pass123`.
pub async fn mariadb(name: &str) -> DockerContainer {
    let password = format!("{name}pass123");
    let db = DockerContainer::start(ContainerSpec {
        image: crate::images::MARIADB,
        container_port: 3306,
        env: vec![
            ("MYSQL_ROOT_PASSWORD", "rootpass123"),
            ("MYSQL_DATABASE", name),
            ("MYSQL_USER", name),
            ("MYSQL_PASSWORD", &password),
        ],
        args: vec![],
        extra_docker_args: vec![],
        temp_dir: None,
    });
    let (user, pass) = (format!("-u{name}"), format!("-p{password}"));
    let ping = || async { db.exec(&["mariadb-admin", "ping", "-h", "127.0.0.1", &user, &pass]).is_ok() };
    let ready = eventually_within(Duration::from_secs(60), Duration::from_secs(1), ping, |up| *up).await;
    assert!(ready, "mariadb never ready:\n{}", db.logs());
    db
}

/// An EPUB of one chapter: its mimetype first, as the format asks.
pub fn epub(title: &str, author: &str) -> Vec<u8> {
    let container = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    let opf = format!(
        r#"<?xml version="1.0"?><package version="3.0" unique-identifier="id" xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">urn:palantarr:{title}</dc:identifier><dc:title>{title}</dc:title><dc:creator>{author}</dc:creator><dc:language>en</dc:language></metadata><manifest><item id="c1" href="c1.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="c1"/></spine></package>"#
    );
    let chapter = format!(
        r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>{title}</title></head><body><p>{title}</p></body></html>"#
    );
    zip(&[
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", container.as_bytes()),
        ("content.opf", opf.as_bytes()),
        ("c1.xhtml", chapter.as_bytes()),
    ])
}

/// Grimmory's admin.
pub const GRIMMORY_LOGIN: (&str, &str) = ("admin", "TestPassword123!");

/// Grimmory on MariaDB, set up, with a library of two EPUBs (Frankenstein,
/// Dracula).
pub async fn grimmory() -> Seeded {
    let db = mariadb("grimmory").await;
    let jdbc = format!("jdbc:mariadb://{}:3306/grimmory", db.bridge_ip());
    let books = std::env::temp_dir().join(format!("palantarr-grimmory-seed-{}", std::process::id()));
    std::fs::create_dir_all(&books).unwrap();
    for (title, author) in [("Frankenstein", "Mary Shelley"), ("Dracula", "Bram Stoker")] {
        std::fs::write(books.join(format!("{title}.epub")), epub(title, author)).unwrap();
    }
    let c = DockerContainer::start(ContainerSpec {
        image: crate::images::GRIMMORY,
        container_port: 6060,
        env: vec![
            ("USER_ID", "1000"),
            ("GROUP_ID", "1000"),
            ("TZ", "UTC"),
            ("DATABASE_URL", jdbc.as_str()),
            ("DATABASE_USERNAME", "grimmory"),
            ("DATABASE_PASSWORD", "grimmorypass123"),
        ],
        args: vec![],
        extra_docker_args: vec!["-v".into(), format!("{}:/books", books.display())],
        temp_dir: Some(books),
    });
    c.wait_http("/api/v1/setup/status", Duration::from_secs(120), |s| s == 200).await;
    let (user, password) = GRIMMORY_LOGIN;
    let http = reqwest::Client::new();
    let base = c.base_url.clone();
    let admin = json!({ "name": "Admin", "username": user, "email": "admin@example.com", "password": password });
    let r = http.post(format!("{base}/api/v1/setup")).json(&admin).send().await.unwrap();
    assert!(r.status().is_success(), "setting up: {}", r.status());
    let login = json!({ "username": user, "password": password });
    let tokens: Value =
        http.post(format!("{base}/api/v1/auth/login")).json(&login).send().await.unwrap().json().await.unwrap();
    let token = tokens["accessToken"].as_str().unwrap_or_else(|| panic!("no token: {tokens}")).to_owned();
    let library = json!({ "name": "Books", "icon": "pi pi-book", "paths": [{ "path": "/books" }], "watch": false });
    let r = http.post(format!("{base}/api/v1/libraries")).bearer_auth(&token).json(&library).send().await.unwrap();
    let status = r.status();
    assert!(status.is_success(), "adding the library: {status}: {}", r.text().await.unwrap());
    let books = || async {
        http.get(format!("{base}/api/v1/books")).bearer_auth(&token).send().await.unwrap().json().await.unwrap()
    };
    let books: Value =
        eventually_within(Duration::from_secs(120), Duration::from_secs(2), books, |b| len(b) == 2).await;
    assert!(len(&books) == 2, "never scanned: {books}\n{}", c.logs());
    Seeded::new(vec![c, db], password)
}

/// RomM's admin.
pub const ROMM_LOGIN: (&str, &str) = ("admin", "TestPassword123!");

/// RomM's games, once its `scanned` are as asked, for up to three minutes.
async fn romm_until(base: &str, scanned: impl Fn(&[Value]) -> bool) -> Vec<Value> {
    let (user, password) = ROMM_LOGIN;
    let http = reqwest::Client::new();
    let roms = || async {
        let asked = http.get(format!("{base}/api/roms")).basic_auth(user, Some(password));
        let said: Value = asked.send().await.unwrap().json().await.unwrap();
        said.get("items").unwrap_or(&said).as_array().cloned().unwrap_or_default()
    };
    eventually_within(Duration::from_secs(180), Duration::from_secs(3), roms, |r: &Vec<Value>| scanned(r)).await
}

/// `rom` (in a platform's folder) deleted from the disk of [`romm`]'s RomM,
/// and its library scanned again: what it then says of its games.
pub async fn romm_without(romm: &Seeded, rom: &str) -> Vec<Value> {
    romm.container().exec(&["rm", &format!("/romm/library/roms/{rom}")]).unwrap();
    let (user, password) = ROMM_LOGIN;
    let scan = reqwest::Client::new().post(format!("{}/api/tasks/scan", romm.url()));
    let said = scan.basic_auth(user, Some(password)).send().await.unwrap();
    assert!(said.status().is_success(), "asking for a scan: {}", said.status());
    let name = rom.rsplit('/').next().unwrap();
    let gone = |roms: &[Value]| !roms.iter().any(|r| r["fs_name"] == name && r["missing_from_fs"] != true);
    let roms = romm_until(romm.url(), gone).await;
    assert!(gone(&roms), "never noticed gone: {roms:?}");
    roms
}

/// RomM on MariaDB, with an admin and two ROMs (made-up bytes, matched to
/// nothing) scanned into its library. A scan is asked for over its socket
/// (Socket.IO, here over HTTP long-polling), as its own UI asks.
pub async fn romm() -> Seeded {
    let db = mariadb("romm").await;
    let host = db.bridge_ip();
    let c = DockerContainer::start(ContainerSpec {
        image: crate::images::ROMM,
        container_port: 8080,
        env: vec![
            ("DB_HOST", host.as_str()),
            ("DB_PORT", "3306"),
            ("DB_NAME", "romm"),
            ("DB_USER", "romm"),
            ("DB_PASSWD", "rommpass123"),
            ("ROMM_AUTH_SECRET_KEY", "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"),
            ("TZ", "UTC"),
        ],
        args: vec![],
        extra_docker_args: vec![],
        temp_dir: None,
    });
    c.wait_http("/api/heartbeat", Duration::from_secs(180), |s| s == 200).await;
    let http = reqwest::Client::new();
    let base = c.base_url.clone();
    // The first user needs no login, but its CSRF token.
    let heartbeat = http.get(format!("{base}/api/heartbeat")).send().await.unwrap();
    let csrf = heartbeat
        .headers()
        .get_all(reqwest::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok()?.split(';').next())
        .find_map(|pair| pair.split_once('=').filter(|(name, _)| name.to_ascii_lowercase().contains("csrf")))
        .map(|(name, token)| (format!("{name}={token}"), token.to_owned()));
    let (user, password) = ROMM_LOGIN;
    let admin = json!({ "username": user, "password": password, "email": "admin@example.com", "role": "admin" });
    let mut add = http.post(format!("{base}/api/users")).json(&admin);
    if let Some((cookie, token)) = &csrf {
        add = add.header(reqwest::header::COOKIE, cookie).header("X-CSRFToken", token);
    }
    let r = add.send().await.unwrap();
    let status = r.status();
    assert!(status.is_success(), "adding the admin: {status}: {}", r.text().await.unwrap());
    for (platform, rom) in [("gba", "Super Mario Advance (USA).gba"), ("nes", "Super Mario Bros. (World).nes")] {
        let dir = format!("/romm/library/roms/{platform}");
        let made = format!("mkdir -p '{dir}' && head -c 1024 /dev/zero > '{dir}/{rom}'");
        c.exec(&["sh", "-c", &made]).unwrap();
    }
    let mut login = http.post(format!("{base}/api/login")).basic_auth(user, Some(password));
    if let Some((cookie, token)) = &csrf {
        login = login.header(reqwest::header::COOKIE, cookie).header("X-CSRFToken", token);
    }
    let r = login.send().await.unwrap();
    assert!(r.status().is_success(), "signing in: {}", r.status());
    let session = r
        .headers()
        .get_all(reqwest::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok()?.split(';').next())
        .chain(csrf.iter().map(|(cookie, _)| cookie.as_str()))
        .collect::<Vec<_>>()
        .join("; ");
    let socket = format!("{base}/ws/socket.io/?EIO=4&transport=polling");
    let open = http.get(&socket).header(reqwest::header::COOKIE, &session).send().await.unwrap().text().await.unwrap();
    let sid = open.split("\"sid\":\"").nth(1).and_then(|s| s.split('"').next()).unwrap_or_else(|| panic!("{open}"));
    let socket = format!("{socket}&sid={sid}");
    let send = async |packet: &'static str| {
        let r = http.post(&socket).header(reqwest::header::COOKIE, &session).body(packet).send().await.unwrap();
        assert!(r.status().is_success(), "sending {packet}: {}", r.status());
    };
    send("40").await;
    // Connected (its answer read) before the scan is asked for.
    let connected =
        http.get(&socket).header(reqwest::header::COOKIE, &session).send().await.unwrap().text().await.unwrap();
    assert!(connected.starts_with("40"), "not connected: {connected}");
    send(r#"42["scan",{}]"#).await;
    let roms = romm_until(&base, |roms| roms.len() == 2).await;
    assert_eq!(roms.len(), 2, "never scanned: {roms:?}\n{}", c.logs());
    Seeded::new(vec![c, db], password)
}

/// Breaking Bad, its episodes, a root folder, and its pilot's file (a
/// generated video).
pub async fn sonarr() -> Seeded {
    let sonarr = sonarr_with(81189, 50).await;
    let api = Api { base: format!("{}/api/v3", sonarr.url()), http: reqwest::Client::new() };
    let video = generated_video("Breaking.Bad.S01E01.1080p.mkv");
    placed(&sonarr.containers[0], &video, "/tv/Breaking Bad/Season 01");
    discarded(&video);
    let series = api.get("/series").await[0].clone();
    // Found where it lies, by scanning the series' folder.
    api.post("/command", json!({ "name": "RescanSeries", "seriesId": series["id"] })).await;
    let pilot = |v: &Value| v.as_array().is_some_and(|e| e.iter().any(|e| e["hasFile"] == true));
    api.until(&format!("/episode?seriesId={}&seasonNumber=1", series["id"]), Duration::from_secs(120), pilot).await;
    sonarr
}

/// A series by its TVDB id, with more than `episodes` of its episodes, and
/// a root folder.
pub async fn sonarr_with(tvdb: u32, episodes: usize) -> Seeded {
    let (c, api) = start(crate::images::SONARR, 8989, "SONARR", "/api/v3").await;
    folder(&c, "/tv");
    api.post("/rootfolder", json!({ "path": "/tv" })).await;
    let found = api.get(&format!("/series/lookup?term=tvdb:{tvdb}")).await;
    let mut series = found[0].clone();
    let body = series.as_object_mut().unwrap();
    body.insert("qualityProfileId".into(), json!(1));
    body.insert("rootFolderPath".into(), json!("/tv"));
    body.insert("monitored".into(), json!(true));
    body.insert("seasonFolder".into(), json!(true));
    body.insert("addOptions".into(), json!({ "monitor": "all", "searchForMissingEpisodes": false }));
    let added = api.post("/series", series).await;
    let id = added["id"].as_i64().unwrap();
    api.until(&format!("/episode?seriesId={id}"), Duration::from_secs(120), |v| len(v) > episodes).await;
    checked(&api).await;
    Seeded::new(vec![c], KEY)
}

/// Daft Punk and their albums, a root folder, and Discovery's first track
/// on hand (a generated, silent file, tagged as it).
pub async fn lidarr() -> Seeded {
    let (c, api) = start(crate::images::LIDARR, 8686, "LIDARR", "/api/v1").await;
    folder(&c, "/music");
    api.post(
        "/rootfolder",
        json!({
            "name": "Music", "path": "/music", "defaultQualityProfileId": 1, "defaultMetadataProfileId": 1,
            "defaultMonitorOption": "all", "defaultNewItemMonitorOption": "all", "defaultTags": []
        }),
    )
    .await;
    let found = api.get("/artist/lookup?term=lidarr:056e4f3e-d505-4dad-8ec1-d04f521cbb56").await;
    let mut artist = found[0].clone();
    let body = artist.as_object_mut().unwrap();
    body.insert("qualityProfileId".into(), json!(1));
    body.insert("metadataProfileId".into(), json!(1));
    body.insert("rootFolderPath".into(), json!("/music"));
    body.insert("monitored".into(), json!(true));
    body.insert("addOptions".into(), json!({ "monitor": "all", "searchForMissingAlbums": false }));
    let added = api.post("/artist", artist).await;
    let id = added["id"].as_i64().unwrap();
    api.until(&format!("/album?artistId={id}"), Duration::from_secs(180), |v| len(v) > 3).await;
    one_more_time(&c, &api, id).await;
    checked(&api).await;
    Seeded::new(vec![c], KEY)
}

/// Discovery's first track, imported for `artist` where it lies.
async fn one_more_time(c: &DockerContainer, api: &Api, artist: i64) {
    let dir = "/music/Daft Punk/Discovery (2001)";
    let tags = ["artist=Daft Punk", "album_artist=Daft Punk", "album=Discovery", "title=One More Time", "track=1"];
    let audio = generated("01 - One More Time.flac", "-f lavfi -i anullsrc=r=22050:cl=mono -t 2", &tags);
    placed(c, &audio, dir);
    discarded(&audio);
    manually_imported(api, dir, &format!("artistId={artist}"), |file| {
        let track = &file["tracks"][0];
        assert!(track["title"] == "One More Time", "Lidarr took it for another: {file}");
        // Its rejection, the album's other tracks missing, is no bar to a manual import.
        json!({ "path": file["path"], "artistId": artist, "albumId": track["albumId"],
            "albumReleaseId": file["albumReleaseId"], "trackIds": [track["id"]], "quality": file["quality"],
            "indexerFlags": 0, "disableReleaseSwitching": true })
    })
    .await;
    api.until(&format!("/trackfile?artistId={artist}"), Duration::from_secs(120), |v| len(v) == 1).await;
}

/// Dracula as an ebook and an audiobook, the ebook on hand (a generated
/// epub). Adding a book adds its author's whole catalogue, unmonitored: all
/// but Dracula are deleted again.
pub async fn chaptarr() -> Seeded {
    let (c, api) = start(crate::images::CHAPTARR, 8789, "CHAPTARR", "/api/v1").await;
    // (format, its folder type and metadata profile, its quality profile)
    let formats = [("ebook", 2, 1), ("audiobook", 1, 2)];
    for (format, kind, quality) in formats {
        let path = format!("/books/{format}s");
        folder(&c, &path);
        api.post(
            "/rootfolder",
            json!({
                "name": format, "path": path, "folderType": kind,
                format!("{format}QualityProfileId"): quality, format!("{format}MetadataProfileId"): kind,
                "defaultMonitorOption": "all", "defaultNewItemMonitorOption": "all", "isCalibreLibrary": false
            }),
        )
        .await;
    }
    for (format, kind, quality) in formats {
        api.post(
            "/book/import",
            json!({
                "foreignBookId": "gr:3165724", "foreignAuthorId": "gr:6988", "mediaType": format,
                "rootFolder": format!("/books/{format}s"), "qualityProfileId": quality, "metadataProfileId": kind,
                "authorMonitoring": {
                    "monitor": "none", "ebookMonitored": format == "ebook",
                    "audiobookMonitored": format == "audiobook", "searchForMissing": false
                }
            }),
        )
        .await;
    }
    let books = api.get("/book").await;
    for b in books.as_array().unwrap().iter().filter(|b| b["monitored"] != true) {
        let id = b["id"].as_i64().unwrap();
        let r = api
            .http
            .delete(format!("{}/book/{id}?deleteFiles=false&addImportListExclusion=false", api.base))
            .header("X-Api-Key", KEY)
            .send()
            .await
            .unwrap();
        assert!(r.status().is_success(), "DELETE book {id}: {}", r.status());
    }
    let left = api.get("/book").await;
    assert_eq!(len(&left), 2, "Dracula, once in each format: {left}");
    dracula_ebook(&c, &api).await;
    checked(&api).await;
    Seeded::new(vec![c], KEY)
}

/// Dracula's ebook, imported where it lies as the book's own edition: the
/// one Chaptarr matches it to would replace it.
async fn dracula_ebook(c: &DockerContainer, api: &Api) {
    let dir = "/books/ebooks/Bram Stoker/Dracula";
    let file = scratch("Dracula - Bram Stoker.epub");
    std::fs::write(&file, epub("Dracula", "Bram Stoker")).unwrap();
    placed(c, &file, dir);
    discarded(&file);
    let book = api.get("/book?mediaType=ebook").await[0].clone();
    let editions = api.get(&format!("/edition?bookId={}", book["id"])).await;
    let own = editions.as_array().and_then(|e| e.iter().find(|e| e["foreignEditionId"] == book["foreignEditionId"]));
    let edition =
        own.unwrap_or_else(|| panic!("the book's own edition isn't among its editions: {book}"))["id"].clone();
    manually_imported(api, dir, &format!("authorId={}", book["authorId"]), |file| {
        assert!(len(&file["rejections"]) == 0, "Chaptarr won't take it: {}", file["rejections"]);
        assert!(file["book"]["id"] == book["id"], "Chaptarr took it for another: {file}");
        json!({ "path": file["path"], "authorId": book["authorId"], "bookId": book["id"], "editionId": edition,
            "foreignEditionId": book["foreignEditionId"], "quality": file["quality"], "indexerFlags": 0,
            "disableReleaseSwitching": true })
    })
    .await;
    api.until(&format!("/bookfile?bookId={}", book["id"]), Duration::from_secs(120), |v| len(v) == 1).await;
}

/// Prowlarr with one indexer: a Torznab feed of two public-domain films,
/// served from `feed/`. The Internet Archive's own indexer can't be saved:
/// the Archive stalls requests from Prowlarr's user agent.
pub async fn prowlarr() -> Seeded {
    let here = env!("CARGO_MANIFEST_DIR");
    let feed =
        crate::serve_files(Path::new(&format!("{here}/feed")), Some(Path::new(&format!("{here}/feed/default.conf"))))
            .await;
    feed.wait_http("/api?t=caps", Duration::from_secs(30), |s| s == 200).await;
    let (c, api) = start(crate::images::PROWLARR, 9696, "PROWLARR", "/api/v1").await;
    let schema = api.get("/indexer/schema").await;
    let mut indexer = schema
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["implementation"] == "Torznab" && i["fields"][0]["value"] == "")
        .expect("Prowlarr has a generic Torznab indexer")
        .clone();
    indexer["fields"][0]["value"] = json!(format!("http://{}", feed.bridge_ip()));
    let body = indexer.as_object_mut().unwrap();
    body.insert("name".into(), json!(FEED));
    body.insert("enable".into(), json!(true));
    body.insert("appProfileId".into(), json!(1));
    api.post("/indexer", indexer).await;
    Seeded::new(vec![c, feed], KEY)
}

/// The seeded Prowlarr's indexer.
pub const FEED: &str = "Public Domain Films";

/// Nothing yet: its corpus's first case adds a torrent through the plugin.
/// CSRF checks are off, since the recorder passes on the plugin's `Origin`
/// (its own address) to a different host.
pub async fn qbittorrent() -> Seeded {
    let BootedQBittorrent { container, password } = boot_qbittorrent(false).await;
    Seeded::new(vec![container], &password)
}

/// Two films (The General played) and a series, as short generated videos.
pub async fn jellyfin() -> Seeded {
    let up = bootstrap_jellyfin("seed").await;
    let played = format!("/UserPlayedItems/{{id}}?userId={}", up.user_id);
    films_and_a_series(up, "/usr/lib/jellyfin-ffmpeg/ffmpeg", &played).await
}

/// [`jellyfin`]'s, in Emby. A new one has its catalogues only once it's been
/// started again, so what they'd say is beside each, with a poster and when
/// it was added, and what it recommends a film by: a genre and a tag in common.
pub async fn emby() -> Seeded {
    const ALIKE: &str = "<genre>Classics</genre><tag>Public domain</tag>";
    let up = bootstrap_emby("seed").await;
    for (dir, nfo, ids, added) in [
        ("/media/movies/Night of the Living Dead (1968)", "movie", "<tmdbid>10331</tmdbid>", "2026-11-01"),
        ("/media/movies/The General (1926)", "movie", "<tmdbid>961</tmdbid><imdbid>tt0017925</imdbid>", "2026-11-02"),
        ("/media/tv/The Twilight Zone (1959)", "tvshow", "<tmdbid>6357</tmdbid><tvdbid>73587</tvdbid>", "2026-11-03"),
    ] {
        let (title, year) = dir.rsplit('/').next().and_then(|n| n.trim_end_matches(')').split_once(" (")).unwrap();
        let about =
            format!("<title>{title}</title><year>{year}</year>{ALIKE}{ids}<dateadded>{added} 12:00:00</dateadded>");
        let write = format!(
            "mkdir -p '{dir}' && echo '<?xml version=\"1.0\"?><{nfo}>{about}</{nfo}>' > '{dir}/{nfo}.nfo' && \
             /bin/ffmpeg -loglevel error -f lavfi -i color=c=gray:s=200x300 -frames:v 1 '{dir}/poster.jpg'"
        );
        up.container.exec(&["sh", "-c", &write]).unwrap();
    }
    let played = format!("/Users/{}/PlayedItems/{{id}}", up.user_id);
    films_and_a_series(up, "/bin/ffmpeg", &played).await
}

/// Two films (The General played, by a post to `played` of its id) and a
/// series, their videos made by the server's own `ffmpeg`.
async fn films_and_a_series(up: BootstrappedMediaServer, ffmpeg: &str, played: &str) -> Seeded {
    let BootstrappedMediaServer { container: c, api_key, user_id, .. } = up;
    let videos = [
        "/media/movies/Night of the Living Dead (1968)/Night of the Living Dead (1968).mkv",
        "/media/movies/The General (1926)/The General (1926).mkv",
        "/media/tv/The Twilight Zone (1959)/Season 01/The Twilight Zone (1959) - S01E01.mkv",
    ];
    for v in videos {
        let dir = v.rsplit_once('/').unwrap().0;
        c.exec(&[
            "sh",
            "-c",
            &format!(
                "mkdir -p '{dir}' && {ffmpeg} -loglevel error -f lavfi \
                 -i color=c=black:s=320x240:d=2 -c:v libx264 '{v}'"
            ),
        ])
        .unwrap();
    }
    let http = reqwest::Client::new();
    let base = c.base_url.clone();
    let send = |method: reqwest::Method, path: String| {
        http.request(method, format!("{base}{path}"))
            .header("Authorization", format!(r#"MediaBrowser Token="{api_key}""#))
    };
    for (name, kind, path) in [("Films", "movies", "/media/movies"), ("Series", "tvshows", "/media/tv")] {
        let r = send(
            reqwest::Method::POST,
            format!("/Library/VirtualFolders?name={name}&collectionType={kind}&paths={path}&refreshLibrary=true"),
        )
        .json(&json!({ "LibraryOptions": {} }))
        .send()
        .await
        .unwrap();
        assert!(r.status().is_success(), "adding {name}: {}", r.status());
    }
    // Scanned, and matched to their catalogue ids.
    let items = format!("/Items?userId={user_id}&Recursive=true&IncludeItemTypes=Movie,Series&Fields=ProviderIds");
    let scanned = || async { send(reqwest::Method::GET, items.clone()).send().await.unwrap().json().await.unwrap() };
    let matched = |v: &Value| {
        let all = v["Items"].as_array().cloned().unwrap_or_default();
        all.len() == 2 + 1 && all.iter().all(|i| i["ProviderIds"]["Tmdb"].is_string())
    };
    let v: Value = eventually_within(Duration::from_secs(300), Duration::from_secs(3), scanned, matched).await;
    assert!(matched(&v), "never scanned and matched: {v}");
    let found = v["Items"].as_array().cloned().unwrap_or_default();
    let general = found.iter().find(|i| i["Name"] == "The General").expect("The General");
    let id = general["Id"].as_str().unwrap();
    let r = send(reqwest::Method::POST, played.replace("{id}", id)).send().await.unwrap();
    assert!(r.status().is_success(), "marking played: {}", r.status());
    Seeded::new(vec![c], &api_key).named("user", user_id)
}

/// A stored (uncompressed) zip, which is all a CBZ needs to be.
fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    fn crc32(data: &[u8]) -> u32 {
        !data.iter().fold(!0u32, |c, &b| {
            (0..8).fold(c ^ u32::from(b), |c, _| if c & 1 == 1 { (c >> 1) ^ 0xedb8_8320 } else { c >> 1 })
        })
    }
    let (mut out, mut central) = (Vec::new(), Vec::new());
    for (name, data) in files {
        let (crc, size, offset) = (crc32(data), data.len() as u32, out.len() as u32);
        // version 20, no flags, stored, 1980-01-01 00:00
        let common = [&20u16.to_le_bytes()[..], &[0, 0, 0, 0, 0, 0, 0x21, 0]].concat();
        let sizes = [crc.to_le_bytes(), size.to_le_bytes(), size.to_le_bytes()].concat();
        let name_len = (name.len() as u16).to_le_bytes();
        out.extend(
            [&0x0403_4b50u32.to_le_bytes()[..], &common, &sizes, &name_len, &[0, 0], name.as_bytes(), data].concat(),
        );
        central.extend(
            [
                &0x0201_4b50u32.to_le_bytes()[..],
                &20u16.to_le_bytes(),
                &common,
                &sizes,
                &name_len,
                &[0; 12],
                &offset.to_le_bytes(),
                name.as_bytes(),
            ]
            .concat(),
        );
    }
    let (at, count) = (out.len() as u32, (files.len() as u16).to_le_bytes());
    let end = [&0x0605_4b50u32.to_le_bytes()[..], &[0; 4], &count, &count].concat();
    out.extend([&central[..], &end, &(central.len() as u32).to_le_bytes(), &at.to_le_bytes(), &[0, 0]].concat());
    out
}

/// A one-page comic, with its ComicInfo, saying `age_rating` if any.
pub fn cbz(series: &str, number: u32, year: u32, publisher: &str, age_rating: Option<&str>) -> Vec<u8> {
    const PAGE: [u8; 70] = [
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00,
        0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00,
        0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0x64, 0x60, 0xf8, 0x5f, 0x0f, 0x00, 0x02, 0x87, 0x01, 0x80,
        0xeb, 0x47, 0xba, 0x92, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];
    let rated = age_rating.map(|r| format!("<AgeRating>{r}</AgeRating>")).unwrap_or_default();
    let info = format!(
        "<?xml version=\"1.0\"?>\n<ComicInfo><Series>{series}</Series><Number>{number}</Number>\
         <Year>{year}</Year><Publisher>{publisher}</Publisher>{rated}</ComicInfo>\n"
    );
    zip(&[("ComicInfo.xml", info.as_bytes()), ("001.png", &PAGE)])
}

/// Comics (Little Nemo in Slumberland, two books, read) and manga
/// (Norakuro, one book, unread, for teens), as generated one-page CBZs.
/// Two comic issues and a manga volume as generated CBZs, under
/// `comics/` and `manga/` in a folder of their own, for a comics server
/// to scan.
fn comic_books(server: &str) -> std::path::PathBuf {
    let data = std::env::temp_dir().join(format!("palantarr-{server}-seed-{}", std::process::id()));
    let books = [
        ("comics/Little Nemo in Slumberland", "Little Nemo in Slumberland", 1, 1905, "New York Herald", None),
        ("comics/Little Nemo in Slumberland", "Little Nemo in Slumberland", 2, 1906, "New York Herald", None),
        ("manga/Norakuro", "Norakuro", 1, 1931, "Kodansha", Some("Teen")),
    ];
    for (dir, series, n, year, publisher, rated) in books {
        let at = data.join(dir);
        std::fs::create_dir_all(&at).unwrap();
        std::fs::write(at.join(format!("{series} v{n:02}.cbz")), cbz(series, n, year, publisher, rated)).unwrap();
    }
    data
}

/// Komga's admin, as [`komga_seeing`] claims it.
pub const KOMGA_LOGIN: (&str, &str) = ("admin@example.com", "TestPassword123!");

/// A Komga claimed by its admin, with no library, seeing `data` at `/data`;
/// `temp_dir` is removed with it.
pub async fn komga_seeing(data: &std::path::Path, temp_dir: Option<std::path::PathBuf>) -> DockerContainer {
    let c = DockerContainer::start(ContainerSpec {
        image: crate::images::KOMGA,
        container_port: 25600,
        env: vec![("TZ", "UTC")],
        args: vec![],
        extra_docker_args: crate::sharing(Some(data)),
        temp_dir,
    });
    c.wait_http("/api/v1/claim", Duration::from_secs(120), |s| s == 200).await;
    let r = reqwest::Client::new()
        .post(format!("{}/api/v1/claim", c.base_url))
        .header("X-Komga-Email", KOMGA_LOGIN.0)
        .header("X-Komga-Password", KOMGA_LOGIN.1)
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success(), "claiming: {}", r.status());
    c
}

pub async fn komga() -> Seeded {
    let data = comic_books("komga");
    let c = komga_seeing(&data.clone(), Some(data)).await;
    let ((user, password), base, http) = (KOMGA_LOGIN, c.base_url.clone(), reqwest::Client::new());
    let send = |method: reqwest::Method, path: &str| {
        http.request(method, format!("{base}/api/{path}")).basic_auth(user, Some(password))
    };
    for (name, root) in [("Comics", "/data/comics"), ("Manga", "/data/manga")] {
        let r = send(reqwest::Method::POST, "v1/libraries")
            .json(&json!({ "name": name, "root": root }))
            .send()
            .await
            .unwrap();
        assert!(r.status().is_success(), "adding {name}: {}", r.status());
    }
    let listed =
        || async { send(reqwest::Method::GET, "v1/series?size=50").send().await.unwrap().json().await.unwrap() };
    let scanned = |v: &Value| {
        let all = v["content"].as_array().cloned().unwrap_or_default();
        let books: u64 = all.iter().filter_map(|s| s["booksCount"].as_u64()).sum();
        all.len() == 2 && books == 3
    };
    let v: Value = eventually_within(Duration::from_secs(180), Duration::from_secs(2), listed, scanned).await;
    assert!(scanned(&v), "never scanned: {v}");
    let series = v["content"].as_array().cloned().unwrap_or_default();
    let nemo = series.iter().find(|s| s["name"] == "Little Nemo in Slumberland").expect("Little Nemo");
    let id = nemo["id"].as_str().unwrap();
    let r = send(reqwest::Method::POST, &format!("v1/series/{id}/read-progress")).send().await.unwrap();
    assert!(r.status().is_success(), "marking read: {}", r.status());
    let key: Value = send(reqwest::Method::POST, "v2/users/me/api-keys")
        .json(&json!({ "comment": "palantarr" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    Seeded::new(vec![c], key["key"].as_str().expect("an API key"))
}

/// The comic books (Little Nemo read) in a comics and a manga library.
pub async fn kavita() -> Seeded {
    let data = comic_books("kavita");
    let c = DockerContainer::start(ContainerSpec {
        image: crate::images::KAVITA,
        container_port: 5000,
        env: vec![("TZ", "UTC")],
        args: vec![],
        extra_docker_args: vec!["-v".into(), format!("{}:/data", data.display())],
        temp_dir: Some(data),
    });
    c.wait_http("/api/health", Duration::from_secs(120), |s| s == 200).await;
    let http = reqwest::Client::new();
    let base = c.base_url.clone();
    let admin = json!({ "username": "admin", "password": "TestPassword123!", "email": "admin@example.com" });
    let user: Value =
        http.post(format!("{base}/api/Account/register")).json(&admin).send().await.unwrap().json().await.unwrap();
    let (token, key) = (user["token"].as_str().expect("a token"), user["apiKey"].as_str().expect("an API key"));
    let send = |path: &str, body: Value| http.post(format!("{base}/api/{path}")).bearer_auth(token).json(&body);
    // Kavita's types and metadata providers: comic 1 with 2, manga 0 with 3. It scans one library at a
    // time and drops a scan asked for during another, so each is added once the one before is in.
    let mut series = Vec::new();
    for (n, (name, kind, provider, folder)) in
        [("Comics", 1, 2, "/data/comics"), ("Manga", 0, 3, "/data/manga")].into_iter().enumerate()
    {
        let library = json!({ "name": name, "type": kind, "folders": [folder], "fileGroupTypes": [1],
            "excludePatterns": [], "metadataProvider": provider,
            // On, as Kavita's own form adds a library.
            "includeInDashboard": true, "includeInRecommended": true, "includeInSearch": true, "enableMetadata": true });
        let r = send("Library/create", library).send().await.unwrap();
        assert!(r.status().is_success(), "adding {name}: {}", r.status());
        let listed = || async {
            let all: Value = send("Series/all-v2", json!({})).send().await.unwrap().json().await.unwrap();
            all.as_array().cloned().unwrap_or_default()
        };
        series =
            eventually_within(Duration::from_secs(120), Duration::from_secs(2), listed, |a| a.len() == n + 1).await;
        assert!(series.len() == n + 1, "{name} never scanned: {series:?}");
    }
    let nemo = series.iter().find(|s| s["name"] == "Little Nemo in Slumberland").expect("Little Nemo");
    let r = send("Reader/mark-read", json!({ "seriesId": nemo["id"] })).send().await.unwrap();
    assert!(r.status().is_success(), "marking read: {}", r.status());
    Seeded::new(vec![c], key)
}

/// A Docker engine of its own (never this machine's): containers labelled for
/// tiles the palantarr way and the Homepage way, one stopped and one
/// unlabelled. Its API needs no token; the plugin sends the one it's given.
pub async fn docker() -> Seeded {
    let c = DockerContainer::start(ContainerSpec {
        image: crate::images::DIND,
        container_port: 2375,
        env: vec![("DOCKER_TLS_CERTDIR", "")],
        args: vec![],
        extra_docker_args: vec!["--privileged".into()],
        temp_dir: None,
    });
    c.wait_http("/_ping", Duration::from_secs(120), |s| s == 200).await;
    let http = reqwest::Client::new();
    let base = c.base_url.clone();
    let post = |path: &str, body: Value| http.post(format!("{base}{path}")).json(&body);
    let r = post("/images/create?fromImage=busybox&tag=1.36", json!({})).send().await.unwrap();
    assert!(r.status().is_success(), "pulling busybox: {}", r.status());
    r.text().await.unwrap();
    let containers = [
        (
            "web",
            vec!["sleep", "3600"],
            json!({ "palantarr.dashboard.name": "Web", "palantarr.dashboard.group": "Media",
            "palantarr.dashboard.href": "https://web.example", "palantarr.dashboard.order": "1" }),
        ),
        (
            "db",
            vec!["sleep", "3600"],
            json!({ "homepage.name": "Database", "homepage.group": "Storage",
            "homepage.description": "Keeps the records" }),
        ),
        (
            "backup",
            vec!["true"],
            json!({ "palantarr.dashboard.name": "Backup", "palantarr.dashboard.group": "Storage" }),
        ),
        ("hidden", vec!["sleep", "3600"], json!({ "palantarr.dashboard.enable": "false", "homepage.name": "Hidden" })),
        ("sidecar", vec!["sleep", "3600"], json!({})),
    ];
    for (name, cmd, labels) in containers {
        let made: Value = post(
            &format!("/containers/create?name={name}"),
            json!({ "Image": crate::images::BUSYBOX.as_str(), "Cmd": cmd, "Labels": labels }),
        )
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
        let id = made["Id"].as_str().unwrap_or_else(|| panic!("creating {name}: {made}"));
        let r = post(&format!("/containers/{id}/start"), json!({})).send().await.unwrap();
        assert!(r.status().is_success(), "starting {name}: {}", r.status());
        if name == "backup" {
            post(&format!("/containers/{id}/wait"), json!({})).send().await.unwrap().text().await.unwrap();
        }
    }
    Seeded::new(vec![c], "docker-proxy-token")
}

/// A one-node cluster of its own (k3s), reached through `kubectl proxy`: a
/// deployment behind an ingress annotated the palantarr way, one annotated
/// the Homepage way, one opted out and one not annotated. The proxy needs no
/// token; the plugin sends the one it's given.
pub async fn kubernetes() -> Seeded {
    let c = DockerContainer::start(ContainerSpec {
        image: crate::images::K3S,
        container_port: 8001,
        env: vec![],
        args: vec!["server", "--disable=traefik,servicelb,metrics-server,local-storage"],
        extra_docker_args: vec!["--privileged".into()],
        temp_dir: None,
    });
    // Past its first start's churn: its node is Ready.
    let node =
        || async { c.exec(&["kubectl", "wait", "--for=condition=Ready", "node", "--all", "--timeout=5s"]).is_ok() };
    let ready = eventually_within(Duration::from_secs(180), Duration::from_secs(2), node, |up| *up).await;
    assert!(ready, "k3s never ready: {}", c.logs());
    let proxy = ["exec", "-d", &c.id, "kubectl", "proxy", "--address=0.0.0.0", "--port=8001", "--accept-hosts=.*"];
    assert!(std::process::Command::new("docker").args(proxy).status().unwrap().success(), "starting kubectl proxy");
    c.wait_http("/version", Duration::from_secs(60), |s| s == 200).await;
    let http = reqwest::Client::new();
    let base = c.base_url.clone();
    let create = async |path: &str, body: Value| {
        let r = http.post(format!("{base}{path}")).json(&body).send().await.unwrap();
        let status = r.status();
        assert!(status.is_success(), "POST {path}: {status}: {}", r.text().await.unwrap());
    };
    create("/api/v1/namespaces", json!({ "metadata": { "name": "media" } })).await;
    let app = json!({ "app": "web" });
    create(
        "/apis/apps/v1/namespaces/media/deployments",
        json!({
            "metadata": { "name": "web", "labels": app },
            "spec": { "replicas": 1, "selector": { "matchLabels": app }, "template": {
                "metadata": { "labels": app },
                "spec": { "containers": [{ "name": "web", "image": crate::images::BUSYBOX.as_str(), "command": ["sleep", "3600"] }] } } }
        }),
    )
    .await;
    create(
        "/api/v1/namespaces/media/services",
        json!({
            "metadata": { "name": "web" }, "spec": { "selector": app, "ports": [{ "port": 80 }] }
        }),
    )
    .await;
    let ingress = |name: &str, host: &str, annotations: Value, tls: bool| {
        let mut spec = json!({ "rules": [{ "host": host, "http": { "paths": [{ "path": "/", "pathType": "Prefix",
            "backend": { "service": { "name": "web", "port": { "number": 80 } } } }] } }] });
        if tls {
            spec["tls"] = json!([{ "hosts": [host] }]);
        }
        json!({ "metadata": { "name": name, "annotations": annotations }, "spec": spec })
    };
    let ingresses = [
        ingress(
            "web",
            "web.example",
            json!({ "palantarr.io/dashboard-name": "Web",
            "palantarr.io/dashboard-group": "Media", "palantarr.io/dashboard-order": "1" }),
            true,
        ),
        ingress(
            "docs",
            "docs.example",
            json!({ "gethomepage.dev/enabled": "true", "gethomepage.dev/name": "Docs",
            "gethomepage.dev/description": "The manuals" }),
            false,
        ),
        ingress(
            "off",
            "off.example",
            json!({ "palantarr.io/dashboard-enable": "false",
            "palantarr.io/dashboard-name": "Off" }),
            false,
        ),
        ingress("plain", "plain.example", json!({}), false),
    ];
    for body in ingresses {
        create("/apis/networking.k8s.io/v1/namespaces/media/ingresses", body).await;
    }
    let pods = || async {
        http.get(format!("{base}/api/v1/namespaces/media/pods")).send().await.unwrap().json().await.unwrap()
    };
    let ready = |pods: &Value| pods["items"][0]["status"]["containerStatuses"][0]["ready"] == json!(true);
    let pods: Value = eventually_within(Duration::from_secs(180), Duration::from_secs(2), pods, ready).await;
    assert!(ready(&pods), "web never ready: {pods}");
    Seeded::new(vec![c], "kubernetes-proxy-token")
}

/// An Audiobookshelf, its `/audiobooks` mounted from `shelf` (read-only,
/// removed with it) when given.
async fn boot_audiobookshelf(shelf: Option<std::path::PathBuf>) -> DockerContainer {
    let mount = shelf.iter().flat_map(|s| ["-v".into(), format!("{}:/audiobooks:ro", s.display())]).collect();
    let c = DockerContainer::start(ContainerSpec {
        image: crate::images::AUDIOBOOKSHELF,
        container_port: 80,
        env: vec![("TZ", "UTC")],
        args: vec![],
        extra_docker_args: mount,
        temp_dir: shelf,
    });
    c.wait_http("/status", Duration::from_secs(90), |s| s == 200).await;
    c
}

/// Sets up its admin and a library of `/audiobooks`, scanned until it
/// holds `count` items: the admin's token and the items.
async fn shelved(c: &DockerContainer, count: usize) -> (String, Vec<Value>) {
    let http = reqwest::Client::new();
    let base = &c.base_url;
    let (user, password) = ("admin", "TestPassword123!");
    let root = json!({ "newRoot": { "username": user, "password": password } });
    let r = http.post(format!("{base}/init")).json(&root).send().await.unwrap();
    assert!(r.status().is_success(), "init: {}", r.status());
    let login: Value = http
        .post(format!("{base}/login"))
        .json(&json!({ "username": user, "password": password }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let token = login["user"]["token"].as_str().expect("a token").to_owned();
    let send =
        |method: reqwest::Method, path: String| http.request(method, format!("{base}/api/{path}")).bearer_auth(&token);
    let library: Value = send(reqwest::Method::POST, "libraries".into())
        .json(&json!({ "name": "Audiobooks", "mediaType": "book", "folders": [{ "fullPath": "/audiobooks" }] }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let lib = library["id"].as_str().expect("a library id");
    let r = send(reqwest::Method::POST, format!("libraries/{lib}/scan")).send().await.unwrap();
    assert!(r.status().is_success(), "scanning: {}", r.status());
    let items = || async {
        let v: Value =
            send(reqwest::Method::GET, format!("libraries/{lib}/items")).send().await.unwrap().json().await.unwrap();
        v["results"].as_array().cloned().unwrap_or_default()
    };
    let all = eventually_within(Duration::from_secs(120), Duration::from_secs(2), items, |a| a.len() == count).await;
    assert!(all.len() == count, "never scanned: {all:?}\n{}", c.logs());
    (token, all)
}

/// An Audiobookshelf whose library is `shelf`: a folder per item.
pub async fn audiobookshelf_of(shelf: std::path::PathBuf) -> Seeded {
    let count = std::fs::read_dir(&shelf).unwrap().filter(|e| e.as_ref().unwrap().path().is_dir()).count();
    let c = boot_audiobookshelf(Some(shelf)).await;
    let (token, _) = shelved(&c, count).await;
    Seeded::new(vec![c], &token)
}

/// Two audiobooks (Frankenstein finished, and named), as short generated
/// recordings.
pub async fn audiobookshelf() -> Seeded {
    let c = boot_audiobookshelf(None).await;
    let books = [("Mary Shelley", "Frankenstein", 1818), ("Arthur Conan Doyle", "The Hound of the Baskervilles", 1902)];
    for (author, title, year) in books {
        let dir = format!("/audiobooks/{author}/{title}");
        c.exec(&[
            "sh",
            "-c",
            &format!(
                "mkdir -p '{dir}' && ffmpeg -loglevel error -f lavfi -i anullsrc=r=22050:cl=mono -t 2 \\
                 -metadata title='{title}' -metadata artist='{author}' -metadata date={year} \\
                 -c:a libmp3lame '{dir}/{title}.mp3'"
            ),
        ])
        .unwrap();
    }
    let (token, items) = shelved(&c, books.len()).await;
    let frankenstein = items
        .iter()
        .find(|i| i["media"]["metadata"]["title"] == "Frankenstein")
        .unwrap_or_else(|| panic!("no Frankenstein in {items:?}"));
    let id = frankenstein["id"].as_str().unwrap();
    let r = reqwest::Client::new()
        .patch(format!("{}/api/me/progress/{id}", c.base_url))
        .bearer_auth(&token)
        .json(&json!({ "isFinished": true }))
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success(), "finishing: {}", r.status());
    Seeded::new(vec![c], &token).named("item", id.to_owned())
}

/// Signed in through a Jellyfin; what it discovers is TMDB's, through it.
pub async fn seerr() -> Seeded {
    let BootedSeerr { container, jellyfin } = boot_seerr(KEY).await;
    Seeded::new(vec![container, jellyfin.container], KEY)
}

/// Two albums (Scott Joplin, Erik Satie), as short generated tracks.
pub async fn navidrome() -> Seeded {
    let c = DockerContainer::start(ContainerSpec {
        image: crate::images::NAVIDROME,
        container_port: 4533,
        env: vec![("ND_LOGLEVEL", "info")],
        args: vec![],
        extra_docker_args: vec![],
        temp_dir: None,
    });
    c.wait_http("/ping", Duration::from_secs(90), |s| s == 200).await;
    let tracks = [
        ("Scott Joplin", "Ragtime", 1902, 1, "The Entertainer"),
        ("Scott Joplin", "Ragtime", 1902, 2, "Maple Leaf Rag"),
        ("Erik Satie", "Trois Gymnopedies", 1888, 1, "Gymnopedie No. 1"),
    ];
    for (artist, album, year, n, title) in tracks {
        let dir = format!("/music/{artist}/{album}");
        c.exec(&[
            "sh",
            "-c",
            &format!(
                "mkdir -p '{dir}' && ffmpeg -loglevel error -f lavfi -i anullsrc=r=22050:cl=mono -t 2 \
                 -metadata title='{title}' -metadata artist='{artist}' -metadata album_artist='{artist}' \
                 -metadata album='{album}' -metadata date={year} -metadata track={n} \
                 -c:a libmp3lame '{dir}/{n:02} {title}.mp3'"
            ),
        ])
        .unwrap();
    }
    let (user, password) = ("admin", "TestPassword123!");
    let http = reqwest::Client::new();
    let base = c.base_url.clone();
    let r = http
        .post(format!("{base}/auth/createAdmin"))
        .json(&json!({ "username": user, "password": password }))
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success(), "creating the admin: {}", r.status());
    let rest =
        |call: &str, extra: &str| format!("{base}/rest/{call}?u={user}&p={password}&v=1.16.1&c=seed&f=json{extra}");
    let r = http.get(rest("startScan", "&fullScan=true")).send().await.unwrap();
    assert!(r.status().is_success(), "scanning: {}", r.status());
    let newest =
        || async { http.get(rest("getAlbumList2", "&type=newest")).send().await.unwrap().json().await.unwrap() };
    let scanned = |v: &Value| v["subsonic-response"]["albumList2"]["album"].as_array().map_or(0, Vec::len) == 2;
    let v: Value = eventually_within(Duration::from_secs(120), Duration::from_secs(2), newest, scanned).await;
    assert!(scanned(&v), "never scanned: {v}");
    Seeded::new(vec![c], password)
}
