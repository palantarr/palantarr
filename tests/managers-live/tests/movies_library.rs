//! Movies, run end to end on a public-domain library: the Compose stack as
//! it ships (`compose.yaml` and `compose.media.yaml`), with the real TMDB
//! and the real Internet Archive.
//!
//! The library holds four films that share a title with a remake, made up
//! at their running times; Movies' scan names each by the catalogue. Then
//! The Great Train Robbery (1903) is requested: a local directory offers a
//! better release whose link is dead, so its download fails, it's
//! blocklisted, and the next release, from the Archive, is downloaded and
//! filed in the library. The Any profile is set to standard definition: the
//! Archive's HD copies run to gigabytes, and which it answers with changes.
//!
//! Needs the images (`./palantarr.sh build server-wasm web plugin-registry
//! plugin-palantarr-requests plugin-palantarr-movies
//! plugin-palantarr-http-download plugin-palantarr-http-directory
//! plugin-archive-org-integration plugin-tmdb-integration
//! plugin-palantarr-quality`, or `PALANTARR_TAG`'s)
//! and a TMDB key (`PALANTARR_TMDB_INTEGRATION_API_TOKEN`).

#![allow(clippy::unwrap_used)] // Test support: a panic is the failure report.

use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
    time::{Duration, Instant},
};

use palantarr_e2e_integration::{DockerContainer, images, serve_files};
use palantarr_sdk::testing::eventually_within;
use palantarr_stack_tests::components::repo;
use serde_json::{Value, json};

const PROJECT: &str = "palantarr-movies-e2e";
const PORT: &str = "18091";
const PROFILES: &str = "palantarr-requests,palantarr-movies,palantarr-http-download,\
                        palantarr-http-directory,archive-org,tmdb,palantarr-quality";
const PLUGINS: [&str; 7] = [
    "palantarr-requests",
    "palantarr-movies",
    "palantarr-http-download",
    "palantarr-http-directory",
    "archive-org-integration",
    "tmdb-integration",
    "palantarr-quality",
];

/// The library: a title, a file's name, its running time (TMDB's) and the
/// film it is.
const LIBRARY: [(&str, &str, u32, &str); 4] = [
    ("Night of the Living Dead (1968)", "Night.of.the.Living.Dead.1968.1080p.BluRay.x264.mkv", 96, "10331"),
    ("Nosferatu (1922)", "Nosferatu.1922.720p.BluRay.x264.mkv", 94, "653"),
    ("A Star Is Born (1937)", "A.Star.Is.Born.1937.DVDRip.x264.mkv", 111, "22692"),
    ("The Little Shop of Horrors (1960)", "The.Little.Shop.of.Horrors.1960.720p.BluRay.x264.mkv", 73, "24452"),
];

/// The film requested (TMDB's id), and a release of it that can't be fetched.
const WANTED: &str = "5698";
const DEAD: &str = "The.Great.Train.Robbery.1903.480p.DVDRip.x264.mkv";

/// The profile the film is requested in: standard definition only, which
/// the dead release (a DVD's) betters and the Archive's derivatives, named
/// with no quality but SD by their pictures' height, meet.
const PROFILES_SD: &str =
    r#"[{ "id": "any", "name": "Any (SD)", "allowed": "DVD 480p, 480p", "rejectWords": "sample" }]"#;

/// The stack, taken down (volumes too) when dropped.
struct Stack {
    root: PathBuf,
    env: Vec<(&'static str, String)>,
}

impl Stack {
    fn compose(&self, args: &[&str]) -> Output {
        let mut cmd = Command::new("docker");
        cmd.current_dir(&self.root)
            .args(["compose", "--env-file", if cfg!(windows) { "NUL" } else { "/dev/null" }])
            .args(["-f", "compose.yaml", "-f", "compose.media.yaml"])
            .args(args);
        for (k, v) in &self.env {
            cmd.env(k, v);
        }
        cmd.output().expect("docker compose")
    }

    /// Takes down what a run left (an interrupted one leaves its directory
    /// server on the network, which then can't be removed).
    fn clear(&self) {
        let net = format!("{PROJECT}_plugins");
        let attached = Command::new("docker")
            .args(["network", "inspect", "-f", "{{range .Containers}}{{.Name}} {{end}}", &net])
            .output()
            .unwrap();
        for name in String::from_utf8_lossy(&attached.stdout).split_whitespace() {
            let _ = Command::new("docker").args(["network", "disconnect", "-f", &net, name]).output();
        }
        let _ = self.compose(&["down", "-v"]);
    }

    fn logs(&self) -> String {
        String::from_utf8_lossy(&self.compose(&["logs", "--no-color", "--tail=200"]).stdout).into_owned()
    }
}

impl Drop for Stack {
    fn drop(&mut self) {
        self.clear();
    }
}

fn base() -> String {
    format!("http://127.0.0.1:{PORT}/api/v1")
}

async fn get(http: &reqwest::Client, path: &str) -> Value {
    let r = http.get(format!("{}{path}", base())).send().await.unwrap_or_else(|e| panic!("GET {path}: {e}"));
    let status = r.status();
    let body = r.text().await.unwrap_or_default();
    assert!(status.is_success(), "GET {path}: {status} {body}");
    serde_json::from_str(&body).unwrap_or_else(|e| panic!("GET {path}: {e}: {body}"))
}

async fn send(http: &reqwest::Client, method: reqwest::Method, path: &str, body: Value) -> (u16, Value) {
    let r = http.request(method, format!("{}{path}", base())).json(&body).send().await.unwrap();
    let status = r.status().as_u16();
    (status, r.json().await.unwrap_or(Value::Null))
}

/// Waits up to `secs` for `check` to answer something; failing, shows the
/// stack's logs.
async fn until<T, F: std::future::Future<Output = Option<T>>>(
    stack: &Stack,
    secs: u64,
    what: &str,
    check: impl FnMut() -> F,
) -> T {
    until_moving(stack, secs, secs, what, || 0, check).await
}

/// Waits for `check` while `progress` keeps changing: failing after `stall`
/// seconds without a change, or `cap` in all, and showing the stack's logs.
async fn until_moving<T, F: std::future::Future<Output = Option<T>>>(
    stack: &Stack,
    stall: u64,
    cap: u64,
    what: &str,
    progress: impl Fn() -> u64,
    check: impl FnMut() -> F,
) -> T {
    let start = Instant::now();
    let moved = std::cell::Cell::new((progress(), start));
    let stalled = || {
        let now = progress();
        if now != moved.get().0 {
            moved.set((now, Instant::now()));
        }
        moved.get().1.elapsed() >= Duration::from_secs(stall)
    };
    let every = Duration::from_secs(3);
    let found = eventually_within(Duration::from_secs(cap), every, check, |t| t.is_some() || stalled()).await;
    found.unwrap_or_else(|| {
        let (all, still) = (start.elapsed().as_secs(), moved.get().1.elapsed().as_secs());
        panic!("{what}: not in {all}s, {still}s without progress\n{}", stack.logs())
    })
}

/// The bytes of every file under `dir`, staged downloads included.
fn bytes_under(dir: &Path) -> u64 {
    let files = palantarr_file_ops::fs::files_under(dir, usize::MAX);
    files.iter().filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum()
}

/// A fresh, empty directory that containers of any user can write.
fn fresh_dir(path: &Path) {
    let _ = std::fs::remove_dir_all(path);
    std::fs::create_dir_all(path).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o777)).unwrap();
    }
}

/// Makes the library's films: black frames, a frame a second, at each
/// film's running time.
fn make_library(movies: &Path) {
    for (folder, name, minutes, _) in LIBRARY {
        fresh_dir(&movies.join(folder));
        let made = Command::new("docker")
            .args(["run", "--rm", "-v", &format!("{}:/out", movies.join(folder).display()), images::FFMPEG.as_str()])
            .args(["-loglevel", "error", "-f", "lavfi", "-i", &format!("color=c=black:s=16x16:r=1:d={}", minutes * 60)])
            .args(["-c:v", "libx264", "-preset", "ultrafast", &format!("/out/{name}")])
            .output()
            .unwrap();
        assert!(made.status.success(), "making {name}: {}", String::from_utf8_lossy(&made.stderr));
    }
}

#[tokio::test]
async fn movies_runs_a_public_domain_library_end_to_end() {
    assert!(
        std::env::var_os("PALANTARR_TMDB_INTEGRATION_API_TOKEN").is_some(),
        "needs PALANTARR_TMDB_INTEGRATION_API_TOKEN, a TMDB key"
    );
    let root = repo();
    let work = root.join("target/movies-e2e");
    let media = work.join("media");
    make_media(&media);
    let dead = serve_dead_listing(&work.join("dead")).await;
    let stack = start_stack(root, &media, &dead);

    let http = reqwest::Client::builder().timeout(Duration::from_secs(60)).build().unwrap();
    until(&stack, 180, "every plugin registered", || async {
        let plugins = http.get(format!("{}/plugins", base())).send().await.ok()?.json::<Value>().await.ok()?;
        let ids: Vec<&str> = plugins.as_array()?.iter().filter_map(|p| p["id"].as_str()).collect();
        PLUGINS.iter().all(|p| ids.contains(p)).then_some(())
    })
    .await;

    approve_every_grant(&http).await;
    scan_names_the_library(&http, &stack).await;
    request_the_wanted_film(&http, &stack).await;
    assert_the_archive_copy_filed(&http, &stack, &media, &dead).await;
}

/// The media directories, the library's films made in them.
fn make_media(media: &Path) {
    fresh_dir(media);
    for dir in ["library", "library/movies", "downloads", "recycle"] {
        fresh_dir(&media.join(dir));
    }
    make_library(&media.join("library/movies"));
}

/// A directory listing one release, whose file isn't there.
async fn serve_dead_listing(listing: &Path) -> DockerContainer {
    fresh_dir(listing);
    std::fs::write(
        listing.join("index.html"),
        format!(
            "<html><head><title>Index of /</title></head><body><h1>Index of /</h1><hr><pre>\
             <a href=\"../\">../</a>\n<a href=\"{DEAD}\">{DEAD}</a>    04-Dec-2026 10:00    4294967296\n</pre><hr></body></html>"
        ),
    )
    .unwrap();
    serve_files(listing, None).await
}

/// The Compose stack, up, with the dead listing joined to its plugins'
/// network as `films-dead`.
fn start_stack(root: PathBuf, media: &Path, dead: &DockerContainer) -> Stack {
    let sources = json!([{ "name": "Local", "url": "http://films-dead/", "media_type": "movie" }]).to_string();
    let stack = Stack {
        root,
        env: vec![
            ("COMPOSE_PROJECT_NAME", PROJECT.into()),
            ("COMPOSE_PROFILES", PROFILES.into()),
            ("PALANTARR_PORT", PORT.into()),
            ("PALANTARR_TAG", std::env::var("PALANTARR_TAG").unwrap_or_else(|_| "main".into())),
            ("PALANTARR_DEFAULT_PLUGINS", String::new()),
            ("PALANTARR_MEDIA_DIR", media.display().to_string()),
            ("PALANTARR_HTTP_DIRECTORY_SOURCES", sources),
            ("PALANTARR_QUALITY_PROFILES", PROFILES_SD.into()),
            ("PALANTARR_TMDB_INTEGRATION_API_TOKEN", std::env::var("PALANTARR_TMDB_INTEGRATION_API_TOKEN").unwrap()),
        ],
    };
    stack.clear();
    let up = stack.compose(&["up", "-d", "--quiet-pull"]);
    assert!(up.status.success(), "compose up: {}\n{}", String::from_utf8_lossy(&up.stderr), stack.logs());
    let joined = Command::new("docker")
        .args(["network", "connect", "--alias", "films-dead", &format!("{PROJECT}_plugins"), &dead.id])
        .output()
        .unwrap();
    assert!(joined.status.success(), "{}", String::from_utf8_lossy(&joined.stderr));
    stack
}

/// An admin approves what each plugin asks to use.
async fn approve_every_grant(http: &reqwest::Client) {
    let grants = get(http, "/broker/grants").await;
    for g in grants["grants"].as_array().unwrap() {
        let (consumer, capability) = (g["consumer"].as_str().unwrap(), g["capability"].as_str().unwrap());
        let (status, body) = send(
            http,
            reqwest::Method::PUT,
            &format!("/broker/grants/{consumer}/{capability}"),
            json!({ "approved": true }),
        )
        .await;
        assert_eq!(status, 200, "approving {consumer} {capability}: {body}");
    }
}

/// The scan names each film in the library by the catalogue.
async fn scan_names_the_library(http: &reqwest::Client, stack: &Stack) {
    let (status, ran) = send(http, reqwest::Method::POST, "/jobs/palantarr-movies/scan/run", json!({})).await;
    assert_eq!(status, 200, "the scan: {ran}");
    let named = until(stack, 300, "the library named", || async {
        let page = get(http, "/library/page?media_types=movie&limit=500").await;
        // Movies' own: the directory lists its files beside them, as a source.
        let items: Vec<Value> = page["rows"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|i| i["plugin"] == "palantarr-movies")
            .cloned()
            .collect();
        let ids: Vec<String> =
            items.iter().filter_map(|i| i["external_ids"]["tmdb"].as_str().map(str::to_owned)).collect();
        LIBRARY.iter().all(|(_, _, _, tmdb)| ids.iter().any(|i| i == tmdb)).then_some(items)
    })
    .await;
    assert_eq!(named.len(), LIBRARY.len(), "{named:#?}");
}

/// The Great Train Robbery, requested as the UI does: through Requests,
/// which an admin's request needs no approval in. In the Any profile: the
/// Archive's file names carry no quality, which a 1080p profile refuses;
/// here, Any takes standard definition alone.
async fn request_the_wanted_film(http: &reqwest::Client, stack: &Stack) {
    let (status, asked) = send(
        http,
        reqwest::Method::POST,
        "/plugins/palantarr-requests/app/requests",
        json!({
            "plugin": "palantarr-movies",
            "media_type": "movie",
            "item_id": WANTED,
            "variant": "any",
            "title": "The Great Train Robbery",
        }),
    )
    .await;
    assert_eq!(status, 200, "the request: {asked}\n{}", stack.logs());
}

/// The dead release is tried first, and fails; the Archive's is filed.
/// One Archive connection can be slow: the wait lasts while the download
/// grows, and fails once it stops for five minutes.
async fn assert_the_archive_copy_filed(http: &reqwest::Client, stack: &Stack, media: &Path, dead: &DockerContainer) {
    let folder = media.join("library/movies/The Great Train Robbery (1903)");
    let downloads = media.join("downloads");
    let progress = || bytes_under(&downloads);
    // Filed is Movies' row carrying the file's size: whichever SD copy the
    // Archive answers with, in whatever container.
    let size = until_moving(stack, 300, 3600, "The Great Train Robbery filed", progress, || async {
        let rows = get(http, "/datasets/palantarr-movies/movies").await;
        rows["rows"].as_array()?.iter().find(|r| r["title"] == "The Great Train Robbery")?["size_bytes"].as_u64()
    })
    .await;
    let tried = dead.logs();
    assert!(tried.contains(&format!("GET /{DEAD}")) && tried.contains(" 404 "), "the dead release, tried: {tried}");
    assert!((10_000_000..1_000_000_000).contains(&size), "{size} bytes");
    let files: Vec<(PathBuf, u64)> = std::fs::read_dir(&folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some((e.path(), e.metadata().ok()?.len())))
        .collect();
    assert!(files.iter().any(|(_, len)| *len == size), "a {size}-byte file in {}: {files:?}", folder.display());
}
