//! A title its server converts as it plays, kept on a device converted: its
//! parts fetched whole, and played with the server out of reach. Two real
//! servers.

#![allow(clippy::unwrap_used)]

mod common;

use common::followed::{FILM, Film, Followed, Vault, device, file, get, keep, kept};
use palantarr_sdk::{AssetRole, MediaAsset, testing::TempDir};
use palantarr_server::{api::AppState, follow};
use reqwest::StatusCode;
use serde_json::{Value, json};

const LIST: &str = "application/x-list";

/// Film 1, which its server also converts as it plays, `keepable` or not:
/// in two parts and the list of them.
fn converting(keepable: bool) -> Vault {
    let mut film = Film::new("1", "Converted Film");
    let live = MediaAsset::new("live:1", AssetRole::Primary, "A Film (converted)", LIST);
    film.files.push((MediaAsset { converts: Some("file:1".into()), keepable, ..live }, vec![]));
    let vault = Vault::of(vec![film]);
    let part = |name: &str, kind: &str, bytes: &[u8]| (format!("live:1/{name}"), (kind.to_owned(), bytes.to_vec()));
    let all = json!({ "under": "s1", "parts": ["index", "a.ts", "b.ts"] }).to_string();
    vault.parts.lock().unwrap().extend([
        part("parts.json", "application/json", all.as_bytes()),
        part("s1/index", LIST, b"a.ts b.ts"),
        part("s1/a.ts", "video/mp2t", b"first part"),
        part("s1/b.ts", "video/mp2t", b"the second"),
    ]);
    vault
}

async fn set_converted(dev: &str, converted: bool) {
    let rules = json!({ "converted": converted });
    let r = reqwest::Client::new().put(format!("{dev}/api/v1/kept/rules")).json(&rules).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::OK, "{}", r.text().await.unwrap());
}

/// A pass, with what's kept looked after once it's through.
async fn passed(state: &AppState) {
    assert_eq!(follow::pass(state).await.error, None);
    state.follows.as_ref().unwrap().offline().unwrap().tended().await;
}

/// The ids of film 1's files as `dev` lists them to a viewer.
async fn listed(dev: &str) -> Vec<String> {
    let listed = get(&format!("{dev}/api/v1/downloads/vault/film/1/assets")).await;
    listed["assets"].as_array().unwrap().iter().map(|a| a["id"].as_str().unwrap().to_owned()).collect()
}

/// `dev`'s grant for the converted film, as its viewer asks.
async fn granted(dev: &str) -> String {
    let at = format!("{dev}/api/v1/downloads/vault/film/1/grant/live:1");
    let minted: Value = reqwest::Client::new().post(at).send().await.unwrap().json().await.unwrap();
    format!("{dev}{}", minted["url"].as_str().unwrap())
}

#[tokio::test]
async fn a_title_kept_converted_plays_with_the_server_unreachable() {
    let tmp = TempDir::new("kept-converted");
    let mut followed = Followed::with(converting(true)).await;
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    passed(&state).await;
    set_converted(&dev, true).await;
    let line = keep(&dev, "1").await;
    assert_eq!(line["files"], 1, "the converted one in the file's place: {line}");
    assert!(!followed.vault.fetched.lock().unwrap().contains(&"file:1".to_owned()));
    followed.stop().await;

    // As it's found again at the next start.
    let (dev, _) = device(&followed.ui, tmp.path()).await;
    assert_eq!(listed(&dev).await, ["live:1"]);
    let live = granted(&dev).await;
    for (part, kind, bytes) in
        [("index", LIST, "a.ts b.ts"), ("a.ts", "video/mp2t", "first part"), ("b.ts", "video/mp2t", "the second")]
    {
        let r = reqwest::get(format!("{live}/{part}")).await.unwrap();
        assert_eq!((r.status(), r.headers()["content-type"].to_str().unwrap()), (StatusCode::OK, kind), "{part}");
        assert_eq!(r.text().await.unwrap(), bytes);
    }
    let some = reqwest::Client::new().get(format!("{live}/b.ts")).header("range", "bytes=4-5").send().await.unwrap();
    assert_eq!(some.headers()["content-range"], "bytes 4-5/10");
    assert_eq!(some.text().await.unwrap(), "se");
    assert_eq!(reqwest::get(format!("{live}/c.ts")).await.unwrap().status(), StatusCode::NOT_FOUND);
    for way in ["file/live:1", "keep/live:1"] {
        let r = reqwest::get(format!("{dev}/api/v1/downloads/vault/film/1/{way}")).await.unwrap();
        assert_eq!(r.status(), StatusCode::CONFLICT, "only to play: {way}");
    }
}

#[tokio::test]
async fn a_title_is_kept_as_it_is_unless_asked_and_when_its_parts_arent_listed() {
    for (keepable, converted) in [(true, false), (false, true)] {
        let tmp = TempDir::new("kept-as-it-is");
        let followed = Followed::with(converting(keepable)).await;
        let (dev, state) = device(&followed.ui, tmp.path()).await;
        passed(&state).await;
        set_converted(&dev, converted).await;
        keep(&dev, "1").await;
        assert_eq!(listed(&dev).await, ["file:1"]);
        assert_eq!(file(&dev, "1").await, FILM);
    }
}

#[tokio::test]
async fn whats_kept_is_kept_again_when_how_it_should_be_changes_or_its_file_does() {
    let tmp = TempDir::new("kept-again-converted");
    let followed = Followed::with(converting(true)).await;
    followed.vault.replace("1", FILM, "v1");
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    passed(&state).await;
    keep(&dev, "1").await;
    set_converted(&dev, true).await;
    passed(&state).await;
    assert_eq!(listed(&dev).await, ["live:1"]);
    assert_eq!(kept(&dev, "1").await.unwrap()["server_copy"], "unknown");

    let (dev, state) = device(&followed.ui, tmp.path()).await;
    passed(&state).await;
    assert_eq!(kept(&dev, "1").await.unwrap()["server_copy"], "same", "by the file it was converted from");
    followed.vault.replace("1", b"another cut", "v2");
    followed.vault.parts.lock().unwrap().get_mut("live:1/s1/a.ts").unwrap().1 = b"recut".to_vec();
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    passed(&state).await;
    let first = reqwest::get(format!("{}/a.ts", granted(&dev).await)).await.unwrap();
    assert_eq!(first.text().await.unwrap(), "recut");
}

#[tokio::test]
async fn a_conversion_that_stops_leaves_the_copy_before_it() {
    let tmp = TempDir::new("kept-converted-stops");
    let followed = Followed::with(converting(true)).await;
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    passed(&state).await;
    keep(&dev, "1").await;
    followed.vault.parts.lock().unwrap().insert("live:1/parts.json".into(), (LIST.into(), b"{}".to_vec()));
    set_converted(&dev, true).await;
    passed(&state).await;
    let line = kept(&dev, "1").await.unwrap();
    assert!(line["progress"]["error"].is_string(), "said: {line}");
    assert_eq!(file(&dev, "1").await, FILM);
}
