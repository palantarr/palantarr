//! What a device keeps offline, looked after: another copy at the server
//! kept in place of the one here, an archive kept once, and the user's
//! rules, which keep what they asked for or tagged, under a limit.

#![allow(clippy::unwrap_used)]

mod common;

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use common::followed::{FILM, Film, Followed, POSTER, Vault, device, file, get, keep, kept, until};
use palantarr_sdk::{AssetRole, MediaAsset, testing::TempDir};
use palantarr_server::{api::AppState, follow, offline::Network};
use reqwest::StatusCode;
use serde_json::{Value, json};

const NEW: &[u8] = b"another cut of the film, and a longer one than the last";

/// What one kept film takes: its file and its art.
fn size() -> u64 {
    (FILM.len() + POSTER.len()) as u64
}

/// The device's rules set to `rules` over the defaults, and a pass made.
async fn follow_rules(dev: &str, state: &AppState, rules: Value) -> Value {
    let r = palantarr_sdk::testing::client().put(format!("{dev}/api/v1/kept/rules")).json(&rules).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::OK, "{}", r.text().await.unwrap());
    let list = r.json().await.unwrap();
    passed(state).await;
    list
}

/// A pass, with what's kept looked after once it's through.
async fn passed(state: &AppState) {
    assert_eq!(follow::pass(state).await.error, None);
    state.follows.as_ref().unwrap().offline().unwrap().tended().await;
}

/// The ids of what's kept, and why each not kept wasn't.
async fn stands(dev: &str) -> (Vec<String>, Vec<(String, String)>) {
    let list = get(&format!("{dev}/api/v1/kept")).await;
    let text = |v: &Value| v.as_str().unwrap().to_owned();
    let mut ids: Vec<String> = list["items"].as_array().unwrap().iter().map(|k| text(&k["item_id"])).collect();
    ids.sort();
    let passed = list["passed_over"].as_array().into_iter().flatten();
    (ids, passed.map(|p| (text(&p["item_id"]), text(&p["why"]))).collect())
}

/// Opens film `id` as a viewer does, by a grant: its first byte.
async fn play(dev: &str, id: &str) {
    let grant = format!("{dev}/api/v1/downloads/vault/film/{id}/grant/file%3A{id}");
    let grant: Value = palantarr_sdk::testing::client().post(grant).send().await.unwrap().json().await.unwrap();
    let at = format!("{dev}{}", grant["url"].as_str().unwrap());
    let r = palantarr_sdk::testing::client().get(at).header("range", "bytes=0-0").send().await.unwrap();
    assert_eq!(r.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(r.bytes().await.unwrap().len(), 1);
}

// --- The server's copies ---

#[tokio::test]
async fn a_replaced_file_shows_the_kept_copy_out_of_date() {
    let tmp = TempDir::new("offline-replaced");
    let followed = Followed::start().await;
    followed.vault.replace("1", FILM, "v1");
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    passed(&state).await;
    keep(&dev, "1").await;
    followed.vault.replace("1", NEW, "v2");
    followed.vault.gate.forget_permits(tokio::sync::Semaphore::MAX_PERMITS);

    assert_eq!(follow::pass(&state).await.error, None);
    let line = until("the new copy being fetched", async || {
        kept(&dev, "1").await.filter(|k| k["progress"]["step"].as_str().is_some_and(|s| s.starts_with("Fetching")))
    })
    .await;
    assert_eq!(line["server_copy"], "changed", "{line}");
    assert_eq!(file(&dev, "1").await, FILM, "the copy here, until the new one is whole");

    followed.vault.gate.add_permits(1);
    state.follows.as_ref().unwrap().offline().unwrap().tended().await;
    assert_eq!(file(&dev, "1").await, NEW);
    let line = kept(&dev, "1").await.unwrap();
    assert!(line["progress"].is_null() && line["server_copy"] != "changed", "{line}");
}

/// Asked to look (the user's Sync now), a pass reads the server's listing
/// and its copies of what's kept, whenever they were last read; around a
/// viewer it's asked for less.
#[tokio::test]
async fn asked_to_look_a_pass_finds_new_titles_and_replaced_files() {
    let tmp = TempDir::new("offline-asked");
    let followed = Followed::start().await;
    followed.vault.replace("1", FILM, "v1");
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    passed(&state).await;
    keep(&dev, "1").await;
    passed(&state).await;
    followed.vault.films.lock().unwrap().push(Film::new("9", "A New Film"));
    followed.vault.replace("1", NEW, "v2");
    let listed = async || get(&format!("{dev}/api/v1/library/page?media_types=film&q=new")).await["total"].clone();
    let sync = async |path: &str| {
        let r = palantarr_sdk::testing::client().post(format!("{dev}/api/v1/sync/now{path}")).send().await.unwrap();
        assert!(r.status().is_success(), "{}", r.status());
        state.follows.as_ref().unwrap().offline().unwrap().tended().await;
    };
    sync("").await;
    assert_eq!((listed().await, file(&dev, "1").await), (json!(0), FILM.to_vec()), "read a moment ago");
    sync("?look=true").await;
    assert_eq!((listed().await, file(&dev, "1").await), (json!(1), NEW.to_vec()));
}

#[tokio::test]
async fn a_copy_of_no_known_version_is_never_said_to_be_the_servers() {
    let tmp = TempDir::new("offline-unknown");
    let followed = Followed::start().await;
    followed.vault.replace("2", FILM, "v1");
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    passed(&state).await;
    keep(&dev, "1").await;
    keep(&dev, "2").await;
    passed(&state).await;
    assert_eq!(kept(&dev, "1").await.unwrap()["server_copy"], "unknown");
    assert_eq!(kept(&dev, "2").await.unwrap()["server_copy"], "same");
}

#[tokio::test]
async fn a_new_copy_is_kept_while_a_file_of_the_old_one_is_open() {
    let tmp = TempDir::new("offline-open");
    let followed = Followed::start().await;
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    passed(&state).await;
    keep(&dev, "1").await;
    let old = only_file(tmp.path(), "A Film.mkv");
    // As another program has it open: on Windows, one that lets nobody
    // move or remove it.
    let mut open = std::fs::OpenOptions::new();
    open.read(true);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut open, 1);
    let held = open.open(old).unwrap();

    followed.vault.replace("1", NEW, "v2");
    keep(&dev, "1").await;
    assert_eq!(file(&dev, "1").await, NEW);
    drop(held);
    // What the open file held goes at the next start.
    let (again, _) = device(&followed.ui, tmp.path()).await;
    only_file(tmp.path(), "A Film.mkv");
    assert_eq!(file(&again, "1").await, NEW);
}

/// The one file of `name` under `dir`.
fn only_file(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let mut found = vec![];
    let mut dirs = vec![dir.to_owned()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            if entry.path().is_dir() {
                dirs.push(entry.path());
            } else if entry.file_name() == name {
                found.push(entry.path());
            }
        }
    }
    assert_eq!(found.len(), 1, "{found:?}");
    found.remove(0)
}

#[tokio::test]
async fn an_archive_is_kept_once() {
    let part = |n: usize| {
        let named = MediaAsset::new(format!("file:1:{n}"), AssetRole::Other, format!("{n}.jpg"), "image/jpeg");
        (MediaAsset { inside: Some("file:1".into()), ..named }, vec![b'p'; n])
    };
    let mut comic = Film::new("1", "An Archive");
    comic.files.extend([part(1), part(2)]);
    let followed = Followed::with(Vault::of(vec![comic])).await;
    let tmp = TempDir::new("offline-archive");
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    passed(&state).await;
    keep(&dev, "1").await;

    assert_eq!(*followed.vault.fetched.lock().unwrap(), ["file:1:1", "file:1:2"], "each byte fetched once");
    let listed = get(&format!("{dev}/api/v1/downloads/vault/film/1/assets")).await;
    let ids: Vec<&str> = listed["assets"].as_array().unwrap().iter().map(|a| a["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["file:1:1", "file:1:2"], "what a viewer reads, there offline");
}

#[tokio::test]
async fn an_archive_not_all_listed_is_kept_with_its_parts() {
    let file = |id: &str, inside: Option<&str>| {
        let named = MediaAsset::new(id, AssetRole::Other, format!("{id}.bin"), "application/octet-stream");
        (MediaAsset { inside: inside.map(Into::into), ..named }, id.as_bytes().to_vec())
    };
    let mut title = Film::new("1", "Archives");
    // One whose parts aren't all listed, one whose are, one with none.
    let (partly, whole) = ([file("b", None), file("b1", None)], [file("c", None), file("c1", Some("c"))]);
    title.files.extend(partly.into_iter().chain(whole).chain([file("d", None)]));
    let followed = Followed::with(Vault::of(vec![title])).await;
    let tmp = TempDir::new("offline-partly-listed");
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    passed(&state).await;
    keep(&dev, "1").await;

    let listed = get(&format!("{dev}/api/v1/downloads/vault/film/1/assets")).await;
    let ids: Vec<&str> = listed["assets"].as_array().unwrap().iter().map(|a| a["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["file:1", "b", "b1", "c1", "d"]);
}

// --- The rules ---

#[tokio::test]
async fn a_requested_title_is_kept_when_it_arrives() {
    let tmp = TempDir::new("rules-requested");
    let coming = Film { available: false, ..Film::new("1", "Coming") };
    let followed = Followed::with(Vault::of(vec![coming, Film::new("2", "Never Asked For")])).await;
    followed.asked.0.lock().unwrap().push("1".into());
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    passed(&state).await;
    assert_eq!(stands(&dev).await.0, [""; 0], "the rules are off until the user turns them on");

    follow_rules(&dev, &state, json!({ "requested": true })).await;
    assert_eq!(stands(&dev).await.0, [""; 0], "it hasn't arrived");
    followed.vault.change("1", |f| f.available = true);
    follow_rules(&dev, &state, json!({ "requested": true })).await;
    let line = kept(&dev, "1").await.unwrap();
    assert_eq!(line["rule"], "you asked for it", "{line}");
    assert_eq!(stands(&dev).await.0, ["1"], "and nothing else");
    let did = get(&format!("{dev}/api/v1/kept")).await["did"].clone();
    assert_eq!((did[0]["title"].as_str(), did[0]["what"].as_str()), (Some("Coming"), Some("Kept: you asked for it")));
}

#[tokio::test]
async fn a_rule_stays_under_its_limit() {
    let tmp = TempDir::new("rules-limit");
    let film = |id: &str| Film::new(id, &format!("Film {id}")).tagged("holiday");
    let followed = Followed::with(Vault::of(vec![film("1"), film("2")])).await;
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    passed(&state).await;
    let two = json!({ "tags": ["holiday"], "limit_bytes": 2 * size() });
    follow_rules(&dev, &state, two.clone()).await;
    assert_eq!(stands(&dev).await.0, ["1", "2"]);

    // Another comes, and the one opened least lately makes room for it.
    play(&dev, "1").await;
    forget_playing(&state);
    followed.vault.films.lock().unwrap().push(film("3"));
    follow_rules(&dev, &state, two.clone()).await;
    let (ids, why) = stands(&dev).await;
    assert_eq!(ids, ["1", "3"]);
    assert_eq!(why, [("2".to_owned(), "removed to make room for Film 3".to_owned())]);
    let fetched = followed.vault.fetched.lock().unwrap().len();
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    follow_rules(&dev, &state, two).await;
    assert_eq!(stands(&dev).await.0, ["1", "3"], "it doesn't come back to put another out");
    assert_eq!(followed.vault.fetched.lock().unwrap().len(), fetched, "nor is it fetched to see");

    // One larger than the limit is never fetched whole, nor makes room.
    followed.vault.films.lock().unwrap().push(film("4"));
    followed.vault.change("4", |f| f.files[0].0.size_bytes = Some(3 * size()));
    follow_rules(&dev, &state, json!({ "tags": ["holiday"], "limit_bytes": 2 * size() })).await;
    let (ids, why) = stands(&dev).await;
    assert_eq!(ids, ["1", "3"]);
    assert!(why.contains(&("4".to_owned(), "no room under your limit".to_owned())), "{why:?}");

    // The limit made smaller.
    follow_rules(&dev, &state, json!({ "tags": ["holiday"], "limit_bytes": size() })).await;
    assert_eq!(stands(&dev).await.0.len(), 1);
}

#[tokio::test]
async fn a_title_of_no_known_size_stops_at_the_limit_and_is_not_fetched_again() {
    let tmp = TempDir::new("rules-unsized");
    let mut film = Film::new("1", "Unsized").tagged("holiday");
    film.files[0].0.size_bytes = None;
    let followed = Followed::with(Vault::of(vec![film])).await;
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    passed(&state).await;
    let rules = json!({ "tags": ["holiday"], "limit_bytes": 5 });
    follow_rules(&dev, &state, rules.clone()).await;
    let (ids, why) = stands(&dev).await;
    assert_eq!((ids.len(), why[0].1.as_str()), (0, "it takes more than your limit leaves"));
    follow_rules(&dev, &state, rules).await;
    assert_eq!(followed.vault.fetched.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_tag_put_on_a_title_on_the_device_keeps_it() {
    let tmp = TempDir::new("rules-own-tag");
    let film = Film { ids: [("filmref".to_owned(), "f1".to_owned())].into(), ..Film::new("1", "Film 1") };
    let followed = Followed::with(Vault::of(vec![film])).await;
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    let tagged = json!({ "media_type": "film", "external_ids": { "filmref": "f1" } });
    let put =
        palantarr_sdk::testing::client().put(format!("{dev}/api/v1/tags/holiday")).json(&tagged).send().await.unwrap();
    assert_eq!(put.status(), StatusCode::NO_CONTENT);
    follow_rules(&dev, &state, json!({ "tags": ["holiday"] })).await;
    assert_eq!(stands(&dev).await.0, ["1"]);
}

/// Nothing is taken for open any more.
fn forget_playing(state: &AppState) {
    state.follows.as_ref().unwrap().offline().unwrap().all_closed();
}

#[tokio::test]
async fn a_title_kept_by_hand_outlives_the_rules() {
    let tmp = TempDir::new("rules-by-hand");
    let film = |id: &str| Film::new(id, &format!("Film {id}")).tagged("holiday");
    let followed = Followed::with(Vault::of(vec![film("1"), film("2"), film("3")])).await;
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    passed(&state).await;
    keep(&dev, "1").await;
    assert_eq!(kept(&dev, "1").await.unwrap()["rule"], Value::Null);
    follow_rules(&dev, &state, json!({ "tags": ["holiday"], "limit_bytes": 2 * size() })).await;
    assert_eq!(stands(&dev).await.0, ["1", "2"], "what's kept by hand counts");

    // One the rule kept, kept by hand after: nothing is fetched again.
    let fetched = followed.vault.fetched.lock().unwrap().len();
    keep(&dev, "2").await;
    assert_eq!(kept(&dev, "2").await.unwrap()["rule"], Value::Null);
    assert_eq!(followed.vault.fetched.lock().unwrap().len(), fetched);

    // Neither matches now, and there's no room for either: both stay.
    for id in ["1", "2", "3"] {
        followed.vault.change(id, |f| f.tags.clear());
    }
    follow_rules(&dev, &state, json!({ "tags": ["holiday"], "limit_bytes": 1 })).await;
    assert_eq!(stands(&dev).await.0, ["1", "2"]);
}

#[tokio::test]
async fn a_title_removed_by_hand_is_not_kept_again_by_a_rule() {
    let tmp = TempDir::new("rules-removed");
    let followed = Followed::with(Vault::of(vec![Film::new("1", "Film 1").tagged("holiday")])).await;
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    passed(&state).await;
    let rules = json!({ "tags": ["Holiday"] });
    follow_rules(&dev, &state, rules.clone()).await;
    let r = palantarr_sdk::testing::client().delete(format!("{dev}/api/v1/kept/vault/film/1")).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::NO_CONTENT);
    // Started again: nothing was tried lately, and it's remembered.
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    follow_rules(&dev, &state, rules).await;
    assert_eq!(stands(&dev).await, (vec![], vec![("1".to_owned(), "you removed it".to_owned())]));
}

#[tokio::test]
async fn what_matches_no_more_goes_but_not_while_it_plays_or_changes_wait() {
    let tmp = TempDir::new("rules-unmatched");
    let film = |id: &str| Film::new(id, &format!("Film {id}")).tagged("holiday");
    let followed = Followed::with(Vault::of(vec![film("1"), film("2")])).await;
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    passed(&state).await;
    let rules = json!({ "tags": ["holiday"] });
    follow_rules(&dev, &state, rules.clone()).await;

    play(&dev, "1").await;
    for id in ["1", "2"] {
        followed.vault.change(id, |f| f.tags.clear());
    }
    follow_rules(&dev, &state, rules.clone()).await;
    assert_eq!(stands(&dev).await.0, ["1"], "the one being played stays");
    forget_playing(&state);
    follow_rules(&dev, &state, rules).await;
    assert_eq!(stands(&dev).await.0, [""; 0]);
}

#[tokio::test]
async fn a_title_missing_from_a_listing_a_plugin_failed_stays_kept() {
    let tmp = TempDir::new("rules-failed-listing");
    let followed = Followed::with(Vault::of(vec![Film::new("1", "Film 1").tagged("holiday")])).await;
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    passed(&state).await;
    follow_rules(&dev, &state, json!({ "tags": ["holiday"] })).await;
    followed.vault.films.lock().unwrap().clear();
    follow_rules(&dev, &state, json!({ "tags": ["holiday"] })).await;
    assert_eq!(stands(&dev).await.0, ["1"], "not listed isn't known not to match");
}

/// An app that says whether its network is metered.
struct Said(Arc<AtomicBool>);

impl Network for Said {
    fn metered(&self) -> Option<bool> {
        Some(self.0.load(Ordering::SeqCst))
    }
}

/// What the app is told of `state`'s fetching, from now.
fn fetching(state: &AppState) -> Arc<Mutex<Vec<bool>>> {
    let said = Arc::new(Mutex::new(vec![]));
    let record = said.clone();
    let copy = state.follows.as_ref().unwrap().offline().unwrap();
    copy.on_fetching(Arc::new(move |fetching| record.lock().unwrap().push(fetching)));
    said
}

/// An app out of sight is stopped by some systems unless it says it's busy.
#[tokio::test]
async fn the_app_is_told_once_when_fetching_starts_and_once_when_it_is_through() {
    let tmp = TempDir::new("offline-fetching");
    let followed = Followed::start().await;
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    passed(&state).await;
    let said = fetching(&state);

    followed.vault.gate.forget_permits(tokio::sync::Semaphore::MAX_PERMITS);
    for id in ["1", "2"] {
        let kept = format!("{dev}/api/v1/kept/vault/film/{id}");
        assert!(palantarr_sdk::testing::client().put(kept).send().await.unwrap().status().is_success());
    }
    for id in ["1", "2"] {
        until("it being fetched", async || {
            kept(&dev, id).await.filter(|k| k["progress"]["step"].as_str().is_some_and(|s| s.starts_with("Fetching")))
        })
        .await;
    }
    assert_eq!(*said.lock().unwrap(), [true]);
    followed.vault.gate.add_permits(2);
    until("both kept", async || {
        let there = async |id| kept(&dev, id).await.is_some_and(|k| k["progress"].is_null());
        (there("1").await && there("2").await).then_some(())
    })
    .await;
    assert_eq!(*said.lock().unwrap(), [true, false]);
}

/// Android lets no app out of sight say it's busy again.
#[tokio::test]
async fn titles_a_rule_keeps_one_after_another_are_one_fetching() {
    let tmp = TempDir::new("offline-fetching-rule");
    let film = |id: &str| Film::new(id, &format!("Film {id}")).tagged("holiday");
    let followed = Followed::with(Vault::of(vec![film("1"), film("2"), film("3")])).await;
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    passed(&state).await;
    let said = fetching(&state);
    passed(&state).await;
    assert_eq!(*said.lock().unwrap(), [false; 0], "nothing to fetch, nothing said");
    follow_rules(&dev, &state, json!({ "tags": ["holiday"] })).await;
    assert_eq!(stands(&dev).await.0, ["1", "2", "3"]);
    assert_eq!(*said.lock().unwrap(), [true, false]);
}

#[tokio::test]
async fn a_rule_waits_for_a_network_that_is_not_metered() {
    let tmp = TempDir::new("rules-metered");
    let film = |id: &str| Film::new(id, &format!("Film {id}")).tagged("holiday");
    let followed = Followed::with(Vault::of(vec![film("1"), film("2")])).await;
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    passed(&state).await;
    let metered = Arc::new(AtomicBool::new(true));
    state.follows.as_ref().unwrap().offline().unwrap().on_network(Arc::new(Said(metered.clone())));
    let rules = json!({ "tags": ["holiday"], "unmetered_only": true });
    let list = follow_rules(&dev, &state, rules.clone()).await;
    assert_eq!(list["metered"], true);
    let (ids, why) = stands(&dev).await;
    assert_eq!(ids, [""; 0]);
    assert_eq!(why[0].1, "waiting for a network that isn't metered");
    keep(&dev, "2").await; // by hand, over any

    metered.store(false, Ordering::SeqCst);
    follow_rules(&dev, &state, rules).await;
    assert_eq!(stands(&dev).await, (vec!["1".to_owned(), "2".to_owned()], vec![]));
}

#[tokio::test]
async fn the_rules_and_what_they_kept_outlast_a_restart() {
    let tmp = TempDir::new("rules-restart");
    let followed = Followed::with(Vault::of(vec![Film::new("1", "Film 1").tagged("holiday")])).await;
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    passed(&state).await;
    let rules = json!({ "requested": true, "tags": ["holiday"], "limit_bytes": 5_000_000, "unmetered_only": true, "converted": false, "leave_out": ["bonus"] });
    follow_rules(&dev, &state, rules.clone()).await;
    let (again, _) = device(&followed.ui, tmp.path()).await;
    let list = get(&format!("{again}/api/v1/kept")).await;
    assert_eq!(list["rules"], rules);
    assert!(list["items"][0]["rule"].as_str().unwrap().contains("holiday"), "{list}");
}

/// A film of three files: itself, a disc of it and another copy.
#[tokio::test]
async fn a_title_is_kept_without_the_kinds_of_file_left_out() {
    let mut film = Film::new("1", "Film 1");
    let of = |id: &str, kind: &str| {
        let named = MediaAsset::new(id, AssetRole::Primary, format!("{id}.bin"), "application/octet-stream");
        (MediaAsset { kind: Some(kind.into()), ..named }, id.as_bytes().to_vec())
    };
    film.files.extend([of("two", "disc"), of("other", "copy")]);
    let followed = Followed::with(Vault::of(vec![film])).await;
    for (out, files) in [(json!([]), vec!["file:1", "two", "other"]), (json!(["Disc", "copy"]), vec!["file:1"])] {
        let tmp = TempDir::new("rules-kinds");
        let (dev, state) = device(&followed.ui, tmp.path()).await;
        passed(&state).await;
        let kept = async || {
            let listed = get(&format!("{dev}/api/v1/downloads/vault/film/1/assets")).await;
            let ids = listed["assets"].as_array().unwrap().iter().map(|a| a["id"].as_str().unwrap().to_owned());
            ids.collect::<Vec<_>>()
        };
        keep(&dev, "1").await;
        assert_eq!(kept().await, ["file:1", "two"], "the other copy is left out until the user says otherwise");
        follow_rules(&dev, &state, json!({ "leave_out": out })).await;
        assert_eq!(kept().await, files, "changed, it's kept again as it says: {out}");
    }
}
