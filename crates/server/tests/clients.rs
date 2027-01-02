//! palantarr's own apps through a real server: each turned on is fetched from
//! a release, checked, kept and offered without signing in; nothing else is.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex},
};

use palantarr_sdk::testing::{TempDir, eventually};
use palantarr_server::{
    api,
    clients::{Client, Clients, LISTING, Wanted},
    registry::Registry,
};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

const APK: &[u8] = b"the phone's app, as its release has it";

/// `bytes`, then the connection gone.
fn cut(bytes: Vec<u8>) -> axum::body::Body {
    let gone = Err(std::io::Error::other("cut off"));
    axum::body::Body::from_stream(futures::stream::iter([Ok(bytes), gone]))
}

/// A release's files by their path, each asked for written down. One whose
/// bytes end in `...` is cut off there.
#[derive(Clone, Default)]
struct Release {
    files: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Release {
    fn put(&self, path: &str, bytes: &[u8]) {
        self.files.lock().unwrap().insert(path.into(), bytes.into());
    }

    /// Release `version`, its phone's app `bytes` and listed as `listed`.
    fn of(&self, version: &str, bytes: &[u8], listed: &[u8]) {
        let file = format!("palantarr_{version}_arm64.apk");
        let sha256 = hex::encode(Sha256::digest(listed));
        let android = json!({ "file": file, "arch": "arm64", "size": listed.len(), "sha256": sha256 });
        let listing = json!({ "version": version, "clients": { "android": android } });
        self.put(&format!("v{version}/{LISTING}"), listing.to_string().as_bytes());
        self.put(&format!("v{version}/{file}"), bytes);
    }

    fn asked(&self) -> usize {
        self.asked.lock().unwrap().len()
    }

    async fn serve(&self) -> String {
        use axum::{extract::Path, http::StatusCode, response::IntoResponse, routing::get};
        let release = self.clone();
        let answer = async move |Path(path): Path<String>| {
            release.asked.lock().unwrap().push(path.clone());
            match release.files.lock().unwrap().get(&path).cloned() {
                None => StatusCode::NOT_FOUND.into_response(),
                Some(bytes) if bytes.ends_with(b"...") => cut(bytes).into_response(),
                Some(bytes) => bytes.into_response(),
            }
        };
        common::spawn(axum::Router::new().route("/{*path}", get(answer))).await
    }
}

/// A server of `version`, its data in `dir`, with `clients` on.
async fn serving(release: &Release, dir: &Path, version: &str, clients: &[Client], signed: bool) -> common::Server {
    let from = Some(format!("{}/v{{version}}", release.serve().await));
    let store = palantarr_store::Store::in_memory().await.unwrap();
    let wanted = Wanted { clients: clients.to_vec(), from };
    let mut offered = Clients::new(wanted, Some(dir.to_owned()), version.into(), store.clone());
    if !signed {
        offered = offered.unsigned();
    }
    tokio::spawn(offered.clone().run());
    let state = api::AppState::new(Registry::new(), store, None, true)
        .with_login_secret(common::LOGIN_SECRET)
        .with_clients(offered);
    common::Server::serve(state).await
}

/// The phone's app as it's told, once getting it is over.
async fn settled(server: &common::Server) -> Value {
    let url = format!("{}/api/v1/public/clients", server.ui);
    let told = async || reqwest::get(&url).await.unwrap().json::<Value>().await.unwrap()["clients"][0].clone();
    eventually(told, |c| matches!(c["now"].as_str(), Some("ready" | "failed" | "unreleased"))).await
}

async fn file(server: &common::Server) -> reqwest::Response {
    reqwest::get(format!("{}/api/v1/public/clients/android", server.ui)).await.unwrap()
}

async fn check(server: &common::Server) -> Option<Value> {
    let asked = reqwest::Client::new()
        .get(format!("{}/api/v1/doctor", server.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .header("X-Palantarr-Login", common::LOGIN_SECRET);
    common::lines(asked.send().await.unwrap()).await.into_iter().find(|c| c["id"] == "client:android")
}

const PHONE: &[Client] = &[Client::Android];

#[tokio::test]
async fn with_none_turned_on_nothing_is_fetched_or_offered_and_what_was_kept_goes() {
    let (release, dir) = (Release::default(), TempDir::new("clients-off"));
    release.of("1.2.0", APK, APK);
    assert_eq!(settled(&serving(&release, dir.path(), "1.2.0", PHONE, false).await).await["now"], "ready");
    let asked = release.asked();

    let server = serving(&release, dir.path(), "1.2.0", &[], false).await;
    let told: Value = reqwest::get(format!("{}/api/v1/public/clients", server.ui)).await.unwrap().json().await.unwrap();
    assert_eq!(told, json!({ "clients": [] }));
    assert_eq!(file(&server).await.status(), 404);
    assert!(check(&server).await.is_none());
    assert_eq!(release.asked(), asked);
    assert!(!dir.path().join("android").exists());
}

#[tokio::test]
async fn one_turned_on_is_fetched_checked_and_handed_out_to_anyone() {
    let (release, dir) = (Release::default(), TempDir::new("clients-on"));
    release.of("1.2.0", APK, APK);
    let server = serving(&release, dir.path(), "1.2.0", PHONE, false).await;
    let told = settled(&server).await;
    let kept = json!({ "file": "palantarr_1.2.0_arm64.apk", "arch": "arm64", "version": "1.2.0", "size": APK.len(),
        "sha256": hex::encode(Sha256::digest(APK)) });
    assert_eq!(told, json!({ "client": "android", "now": "ready", "kept": kept }));

    let got = file(&server).await;
    assert_eq!(got.headers()["content-type"], "application/vnd.android.package-archive");
    assert_eq!(got.headers()["content-disposition"], "attachment; filename=\"palantarr.apk\"");
    assert_eq!(got.bytes().await.unwrap(), APK);
    let url = format!("{}/api/v1/public/clients/android", server.ui);
    let part = reqwest::Client::new().get(&url).header("Range", "bytes=4-8").send().await.unwrap();
    assert_eq!((part.status().as_u16(), part.bytes().await.unwrap().as_ref()), (206, &APK[4..9]));
    for none in ["linux", "toaster", "..%2fandroid"] {
        let got = reqwest::get(format!("{}/api/v1/public/clients/{none}", server.ui)).await.unwrap();
        assert!(got.status().is_client_error(), "{none}");
    }
    let asked = release.asked();
    for method in [reqwest::Method::POST, reqwest::Method::PUT, reqwest::Method::DELETE] {
        let got = reqwest::Client::new().request(method, &url).send().await.unwrap();
        assert!(got.status().is_client_error());
    }
    assert_eq!(release.asked(), asked, "a visitor starts nothing");
    assert_eq!(check(&server).await.unwrap()["ok"], true);
}

#[tokio::test]
async fn a_file_that_isnt_the_one_listed_or_isnt_whole_is_never_offered() {
    let other = vec![b'x'; APK.len()];
    let (short, cut) = (APK[..20].to_vec(), [&APK[..20], b"..."].concat());
    for (bytes, why) in [(other, "SHA-256"), (short, "20"), (cut, "")] {
        let (release, dir) = (Release::default(), TempDir::new("clients-wrong"));
        release.of("1.2.0", &bytes, APK);
        let server = serving(&release, dir.path(), "1.2.0", PHONE, false).await;
        let told = settled(&server).await;
        assert_eq!((&told["now"], &told["kept"]), (&json!("failed"), &Value::Null), "{told}");
        assert!(told["why"].as_str().unwrap().contains(why), "{told}");
        assert_eq!(file(&server).await.status(), 404);
        assert!(!dir.path().join("android").join("1.2.0").exists(), "nothing of it is left");
        let said = check(&server).await.unwrap();
        assert_eq!((&said["ok"], &said["can_fix"]), (&json!(false), &json!(true)));
    }
}

#[tokio::test]
async fn a_listing_palantarr_didnt_sign_is_refused() {
    let (release, dir) = (Release::default(), TempDir::new("clients-unsigned"));
    release.of("1.2.0", APK, APK);
    let server = serving(&release, dir.path(), "1.2.0", PHONE, true).await;
    let told = settled(&server).await;
    assert!(told["now"] == "failed" && told["why"].as_str().unwrap().contains("sigstore"), "{told}");
    assert!(release.asked.lock().unwrap().iter().all(|path| !path.ends_with(".apk")), "nor is its app fetched");

    release.put(&format!("v1.2.0/{}", palantarr_server::clients::SIGNATURE), b"{}");
    let told = settled(&serving(&release, dir.path(), "1.2.0", PHONE, true).await).await;
    assert!(told["why"].as_str().unwrap().contains("isn't signed by palantarr"), "{told}");
}

#[tokio::test]
async fn a_failure_is_tried_again_when_an_admin_asks() {
    let (release, dir) = (Release::default(), TempDir::new("clients-again"));
    let server = serving(&release, dir.path(), "1.2.0", PHONE, false).await;
    let told = settled(&server).await;
    assert!(told["now"] == "failed" && told["why"].as_str().unwrap().contains("404"), "{told}");
    release.of("1.2.0", APK, APK);
    let fix = format!("{}/api/v1/doctor/fix/client:android", server.ui);
    assert!(reqwest::Client::new().post(&fix).send().await.unwrap().status().is_client_error(), "not a visitor");
    let asked = reqwest::Client::new().post(&fix).header("X-Auth-Request-Email", "ada@example.com");
    assert!(asked.header("X-Palantarr-Login", common::LOGIN_SECRET).send().await.unwrap().status().is_success());
    let got = eventually(async || file(&server).await.status(), |s| s.is_success()).await;
    assert_eq!(got, 200);
}

#[tokio::test]
async fn kept_it_is_offered_offline_and_one_changed_on_disk_is_not() {
    let (release, dir) = (Release::default(), TempDir::new("clients-offline"));
    release.of("1.2.0", APK, APK);
    settled(&serving(&release, dir.path(), "1.2.0", PHONE, false).await).await;
    let (offline, asked) = (Release::default(), release.asked());
    let server = serving(&offline, dir.path(), "1.2.0", PHONE, false).await;
    assert_eq!(settled(&server).await["now"], "ready");
    assert_eq!(file(&server).await.bytes().await.unwrap(), APK);
    assert_eq!((offline.asked(), release.asked()), (0, asked), "nothing is asked for again");

    std::fs::write(dir.path().join("android/1.2.0/palantarr_1.2.0_arm64.apk"), b"something else").unwrap();
    let told = settled(&serving(&offline, dir.path(), "1.2.0", PHONE, false).await).await;
    assert_eq!((&told["now"], &told["kept"]), (&json!("failed"), &Value::Null));
}

#[tokio::test]
async fn after_an_upgrade_the_old_one_is_offered_until_the_new_one_is_here() {
    let (release, dir) = (Release::default(), TempDir::new("clients-upgrade"));
    release.of("1.2.0", APK, APK);
    settled(&serving(&release, dir.path(), "1.2.0", PHONE, false).await).await;

    let told = settled(&serving(&release, dir.path(), "1.3.0", PHONE, false).await).await;
    assert_eq!((&told["now"], &told["kept"]["version"]), (&json!("failed"), &json!("1.2.0")), "not released yet");
    // The last release's, where the new one's should be.
    release.of("1.2.0", APK, APK);
    let old = release.files.lock().unwrap()[&format!("v1.2.0/{LISTING}")].clone();
    release.put(&format!("v1.3.0/{LISTING}"), &old);
    let told = settled(&serving(&release, dir.path(), "1.3.0", PHONE, false).await).await;
    assert!(told["why"].as_str().unwrap().contains("1.2.0's"), "{told}");

    release.of("1.3.0", b"the new one", b"the new one");
    let server = serving(&release, dir.path(), "1.3.0", PHONE, false).await;
    assert_eq!(settled(&server).await["kept"]["version"], "1.3.0");
    assert_eq!(file(&server).await.bytes().await.unwrap().as_ref(), b"the new one");
    assert!(!dir.path().join("android/1.2.0").exists(), "the old one goes");
}

#[tokio::test]
async fn a_build_that_isnt_a_release_fetches_nothing_and_says_so() {
    let (release, dir) = (Release::default(), TempDir::new("clients-local"));
    let server = serving(&release, dir.path(), "local-20270102-030405", PHONE, false).await;
    assert_eq!(settled(&server).await["now"], "unreleased");
    assert_eq!(release.asked(), 0);
    assert!(check(&server).await.unwrap()["message"].as_str().unwrap().contains("not a release"));
}
