//! All that's a user's, taken away from one server as an archive and
//! brought back to another, both real: the archive read here with a ZIP
//! reader alone, and one anyone may have written.

#![allow(clippy::unwrap_used)]

mod common;

use std::{
    io::{Cursor, Write as _},
    sync::atomic::Ordering,
};

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use chrono::Utc;
use common::{
    arcade::{ADA, BO, GAMES, STATE, arcade, at, of, on, there},
    lines,
};
use palantarr_store::{
    Store,
    user_files::{FileLimits, digest_of},
};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

/// An archive of `files`, as anyone may write one.
fn written(files: &[(&str, &str)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
    for (name, body) in files {
        zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

const CONTENTS: (&str, &str) =
    ("palantarr.json", r#"{"format":"palantarr-my-data","version":1,"made_at":"2026-03-05T00:00:00Z"}"#);

#[tokio::test]
async fn a_friend_has_their_account_and_saves_when_the_server_is_gone() {
    let old = there(arcade(&GAMES)).await;
    old.played().await;
    let said = old.get(ADA, "my-data").await;
    assert_eq!(
        (&said["settings"], &said["places"], &said["tags"], &said["files"]),
        (&json!(2), &json!(1), &json!(1), &json!(1))
    );
    let (archive, files) = old.archive(ADA).await;
    drop(old);

    // With nothing but a ZIP reader: the save, as another program opens it.
    assert_eq!(files["files/Micro City/Micro City.srm"], b"SRAM");
    assert_eq!(files["files/Micro City/Micro City.state"], STATE);
    let contents: Value = serde_json::from_slice(&files["palantarr.json"]).unwrap();
    assert_eq!((&contents["format"], &contents["version"]), (&json!("palantarr-my-data"), &json!(1)));
    assert_eq!(contents["missing"], json!([]));
    let all = String::from_utf8_lossy(&archive);
    assert!(!all.contains("s3cret") && !all.contains(BO), "no secret, and no one else");
    let left = contents["left_out"].to_string();
    assert!(left.contains("address in prefs") && left.contains("an admin's limits"), "{left}");

    // Another server, where the game goes by another id.
    let new = there(arcade(&[("x7", "Micro City", "900")])).await;
    let done = new.bring(ADA, &archive).await;
    assert_eq!(done["line"], "brought", "{done}");
    assert_eq!(done["waiting"], json!([]), "{done}");
    assert_eq!(new.get(ADA, "settings").await, json!({ "theme": "dusk", "home": [1, 2] }));
    let place = new.get(ADA, "progress/arcade/game/x7").await["items"][0].clone();
    assert_eq!((&place["position"], &place["cursor"]), (&json!(0.25), &json!("level-2")));
    assert_eq!(new.get(ADA, "tags").await["tags"], json!(["cosy"]));
    assert_eq!(new.doc(ADA, "saves", "x7").await.unwrap()["data"], BASE64.encode(b"SRAM"));
    assert_eq!(new.doc(ADA, "prefs", "all").await.unwrap(), json!({ "volume": 3 }));
    assert_eq!(new.doc(ADA, "window", "all").await, None, "for the device it was on");
    assert!(new.doc(ADA, "states", "x7").await.is_some());
    let state = new.store.user_file_part(of(ADA), &digest_of(STATE), 0, 100).await.unwrap();
    assert_eq!(state.as_deref(), Some(STATE));
    assert_eq!(*new.arcade.asked.lock().unwrap(), [(ADA.to_owned(), "x7".to_owned())]);
    assert_eq!(new.store.stamped_settings(BO).await.unwrap().0.len(), 0);

    let again = new.bring(ADA, &archive).await;
    assert_eq!((&again["added"], &again["both"]), (&json!(0), &json!(0)), "all of it is here: {again}");
}

/// Whichever way it's sent, what a user keeps is refused, and said to be,
/// before it fills the disk the server's own data is on.
#[tokio::test]
async fn what_would_fill_the_servers_disk_is_refused_in_words() {
    let limits = FileLimits { reserve: u64::MAX, ..Default::default() };
    let s = on(Store::in_memory().await.unwrap().limiting_files(limits), arcade(&GAMES), Default::default()).await;
    let doc = json!({ "body": "1", "written_at": "2026-03-05T00:00:00Z" });
    let sha256 = digest_of(b"abc");
    for refused in [
        s.part(ADA, (0, 3), b"abc").await,
        s.send(ADA, Method::PUT, "sync/docs/made-up/notes/one", Some(doc)).await,
        s.send(ADA, Method::PUT, &format!("sync/files/made-up/{sha256}?size=3&at=0"), Some(json!(1))).await,
        s.send(ADA, Method::PUT, "progress/arcade/game/g1", Some(json!({ "position": 0.5 }))).await,
    ] {
        assert_eq!(refused.status(), StatusCode::INSUFFICIENT_STORAGE);
        let said = refused.text().await.unwrap();
        assert!(said.contains("the server's disk is nearly full"), "{said}");
    }
    let settings = s.send(ADA, Method::PATCH, "settings", Some(json!({ "theme": "dusk" }))).await;
    assert!(settings.status().is_success(), "the server's own goes on: {}", settings.status());
}

/// Settings, places and all, a user has as much here as they may, and is
/// told; what they have still comes and goes.
#[tokio::test]
async fn a_user_with_no_room_left_is_told_and_keeps_what_they_have() {
    let limits = FileLimits { user: 3000, ..Default::default() };
    let s = on(Store::in_memory().await.unwrap().limiting_files(limits), arcade(&GAMES), Default::default()).await;
    let put = async |plugin: &str, long: usize| {
        let doc = json!({ "body": json!("x".repeat(long)).to_string(), "written_at": "2026-03-05T00:00:00Z" });
        s.send(ADA, Method::PUT, &format!("sync/docs/{plugin}/notes/one"), Some(doc)).await
    };
    let mut kept = 0;
    let refused = loop {
        let r = put(&format!("made-up-{kept}"), 500).await;
        if !r.status().is_success() {
            break r;
        }
        kept += 1;
        assert!(kept < 10, "a made-up plugin's count too");
    };
    assert_eq!(refused.status(), StatusCode::INSUFFICIENT_STORAGE);
    assert!(refused.text().await.unwrap().contains("something of it has to go first"));
    assert!(put("made-up-0", 400).await.status().is_success(), "smaller than it was");
    let gone = s.send(ADA, Method::DELETE, "sync/docs/made-up-1/notes/one", None).await;
    assert!(gone.status().is_success());
    assert!(put("made-up-9", 500).await.status().is_success(), "its room is given back");
}

/// What can't be taken is said and passed over, however much of it there is.
#[tokio::test]
async fn a_thing_that_cant_be_taken_is_said_and_the_rest_comes() {
    let s = there(arcade(&GAMES)).await;
    let doc = |key: &str, value: &str| {
        json!({ "collection": "prefs", "key": key, "written_at": "2026-03-04T00:00:00Z", "value": { "v": value } })
            .to_string()
    };
    let bad: Vec<String> =
        (0..1100).map(|n| doc(&format!("{n}/../x"), "1").replace("prefs", &format!("Not{n}"))).collect();
    let lines = [doc("long", &"x".repeat(2 << 20)), bad.join("\n"), doc("all", "kept")].join("\n");
    let done = s.bring(ADA, &written(&[CONTENTS, ("documents/arcade.jsonl", &lines)])).await;
    assert_eq!((&done["line"], &done["added"]), (&json!("brought"), &json!(1)));
    let left = done["left_out"].as_array().unwrap();
    assert!(left.iter().any(|l| l["what"] == "a document" && l["why"] == "it's larger than one may be"), "{}", left[0]);
    assert_eq!((left.len(), &left[1000]["what"]), (1001, &json!("101 more")));
    assert_eq!(s.doc(ADA, "prefs", "all").await.unwrap(), json!({ "v": "kept" }));
}

#[tokio::test]
async fn where_they_got_to_is_a_table_another_program_reads() {
    let s = there(arcade(&GAMES)).await;
    s.played().await;
    let day = Utc::now().format("%Y-%m-%d").to_string();
    let place = json!({ "position": 1.0, "finished": true });
    assert!(s.send(ADA, Method::PUT, "progress/arcade/game/g2", Some(place)).await.status().is_success());
    let (archive, files) = s.archive(ADA).await;
    let table = |name: &str| String::from_utf8(files[&format!("tables/{name}.csv")].clone()).unwrap();
    let games = table("Games");
    let rows: Vec<Vec<&str>> = games.lines().map(|l| l.split(',').collect()).collect();
    assert_eq!(rows[0], ["Title", "State", "How far", "Last at (UTC)", "Tags", "gameref"]);
    assert_eq!((&rows[1][..3], &rows[1][4..]), (&["Micro City", "Started", "25%"][..], &["cosy", "900"][..]));
    assert_eq!((&rows[2][..3], rows[2][5]), (&["Orbit Line", "Finished", ""][..], "901"));
    assert!(rows[2][3].starts_with(&day), "{games}");
    // As its plugin says another program imports it: what's finished alone.
    assert_eq!(table("Games (log)"), format!("Name,Year,Day,Labels\r\nOrbit Line,1994,{day},\r\n"));
    assert_eq!(table("Arcade - What you asked for"), "Title,Wanted,gameref\r\nMicro City,yes,900\r\n");
    assert!(!files.keys().any(|f| f.contains("Saved games") || f.contains("Prefs")), "a file is one by itself");

    let new = there(arcade(&GAMES)).await;
    let done = new.bring(ADA, &archive).await;
    assert!(done["line"] == "brought" && !done.to_string().contains("tables/"), "nothing is made of one: {done}");

    let (_, files) = s.archive_but(ADA, "@places,arcade/asked").await;
    let left: Vec<_> = files.keys().filter(|f| f.starts_with("tables/")).collect();
    assert_eq!(left, ["tables/Games (log).csv", "tables/Games.csv"]);
    let games = String::from_utf8(files["tables/Games.csv"].clone()).unwrap();
    assert!(games.contains("Micro City,,,,cosy") && !games.contains("Orbit Line"), "her tags alone: {games}");
}

#[tokio::test]
async fn what_is_left_out_is_in_no_part_of_it_and_said() {
    let s = there(arcade(&GAMES)).await;
    s.played().await;
    let parts = s.get(ADA, "my-data").await["parts"].clone();
    let said: Vec<_> = parts.as_array().unwrap().iter().map(|p| (p["id"].as_str().unwrap(), &p["label"])).collect();
    assert_eq!(
        said,
        [
            ("@settings", &json!("Settings")),
            ("@places", &json!("Places you got to")),
            ("@tags", &json!("Tags")),
            ("arcade/asked", &json!("What you asked for")),
            ("arcade/prefs", &json!("Prefs")),
            ("arcade/saves", &json!("Saved games")),
            ("arcade/states", &json!("States")),
            ("arcade/window", &json!("Window")),
        ]
    );
    assert_eq!((&parts[5]["plugin"], &parts[5]["things"]), (&json!("Arcade"), &json!(1)));

    let (archive, files) = s.archive_but(ADA, "@places,arcade/states,arcade/asked,not-here/any").await;
    assert_eq!(files["files/Micro City/Micro City.srm"], b"SRAM", "the rest is in it");
    assert!(!files.contains_key("files/Micro City/Micro City.state") && !files.contains_key("records/arcade.jsonl"));
    assert_eq!(serde_json::from_slice::<Value>(&files["places.json"]).unwrap(), json!([]));
    assert!(!String::from_utf8_lossy(&files["documents/arcade.jsonl"]).contains("\"states\""));
    let contents: Value = serde_json::from_slice(&files["palantarr.json"]).unwrap();
    let left = contents["left_out"].as_array().unwrap();
    assert!(left.contains(&json!({ "what": "Places you got to", "why": "you left it out" })), "{contents}");
    let states = json!({ "plugin": "arcade", "what": "States", "why": "you left it out" });
    assert!(left.contains(&states), "{contents}");

    // Brought back, it takes nothing away.
    s.bring(ADA, &archive).await;
    assert_eq!(s.get(ADA, "progress/arcade/game/g1").await["items"][0]["cursor"], "level-2");
    assert!(s.doc(ADA, "states", "g1").await.is_some());

    // A plugin whole, which isn't asked then; and all the server's own.
    s.arcade.fails.store(true, Ordering::SeqCst);
    let (_, files) = s.archive_but(ADA, "arcade,@settings,@places,@tags").await;
    assert!(!files.keys().any(|f| f.starts_with("files/") || f.starts_with("documents/")), "{:?}", files.keys());
    let contents: Value = serde_json::from_slice(&files["palantarr.json"]).unwrap();
    assert_eq!(contents["missing"], json!([]), "{contents}");
    let all: Vec<u8> = files.into_values().flatten().collect();
    let all = String::from_utf8_lossy(&all);
    assert!(!all.contains("Micro City") && !all.contains("cosy") && !all.contains("dusk"), "{all}");
}

#[tokio::test]
async fn what_is_here_stays_beside_or_over_what_comes_back() {
    let s = there(arcade(&GAMES)).await;
    s.played().await;
    let (archive, _) = s.archive(ADA).await;
    s.write(ADA, "saves", "g1", &json!({ "data": BASE64.encode(b"LATER") }), 9).await;
    s.write(ADA, "prefs", "all", &json!({ "volume": 9, "address": "https://hook.example/new" }), 9).await;
    assert!(s.send(ADA, Method::PATCH, "settings", Some(json!({ "theme": "dawn" }))).await.status().is_success());
    let done = s.bring(ADA, &archive).await;
    assert_eq!(done["both"], 1, "{done}");
    assert_eq!(s.doc(ADA, "saves", "g1").await.unwrap()["data"], BASE64.encode(b"LATER"));
    let kept = s.store.docs(of(ADA), "saves", "g1#conflict-", None, 10).await.unwrap();
    assert_eq!(kept.len(), 1);
    assert!(kept[0].value.get().contains(&BASE64.encode(b"SRAM")));
    assert_eq!(s.doc(ADA, "prefs", "all").await.unwrap()["volume"], 9, "the one written last");
    assert_eq!(s.get(ADA, "settings").await["theme"], "dawn");

    // An older one here gives way, but for its secret, which no archive has.
    s.store.delete_doc(of(ADA), "prefs", "all", None).await.unwrap().unwrap();
    let older = json!({ "volume": 1, "address": "https://hook.example/kept" });
    s.store
        .put_text(of(ADA), "prefs", "all", &older.to_string(), at(1) - chrono::Days::new(20), None)
        .await
        .unwrap()
        .unwrap();
    s.bring(ADA, &archive).await;
    assert_eq!(
        s.doc(ADA, "prefs", "all").await.unwrap(),
        json!({ "volume": 3, "address": "https://hook.example/kept" })
    );
}

#[tokio::test]
async fn what_its_plugin_puts_together_is_asked_of_it() {
    let s = there(arcade(&GAMES)).await;
    let best = async |score: u64, day| s.write(ADA, "best", "all", &json!({ "score": score }), day).await;
    best(300, 1).await;
    let (archive, _) = s.archive(ADA).await;
    best(500, 9).await;
    let done = s.bring(ADA, &archive).await;
    assert_eq!((&done["added"], &done["both"]), (&json!(0), &json!(0)), "the higher one is here: {done}");
    assert_eq!(s.doc(ADA, "best", "all").await.unwrap()["score"], 500);
    // Later, and lower.
    best(100, 10).await;
    assert_eq!(s.bring(ADA, &archive).await["added"], 1);
    assert_eq!(s.doc(ADA, "best", "all").await.unwrap()["score"], 300);

    best(100, 11).await;
    s.arcade.fails.store(true, Ordering::SeqCst);
    let done = s.bring(ADA, &archive).await;
    assert!(done["waiting"].to_string().contains("out of order"), "{done}");
    assert_eq!(s.doc(ADA, "best", "all").await.unwrap()["score"], 100, "nothing is guessed");
}

#[tokio::test]
async fn what_has_no_title_here_waits_and_is_placed_once_it_does() {
    let old = there(arcade(&GAMES)).await;
    old.played().await;
    let (archive, _) = old.archive(ADA).await;
    let new = there(arcade(&[("z", "Something Else", "1")])).await;
    let done = new.bring(ADA, &archive).await;
    let titles: Vec<&str> = done["waiting"].as_array().unwrap().iter().map(|w| w["title"].as_str().unwrap()).collect();
    assert!(titles.iter().all(|t| *t == "Micro City") && !titles.is_empty(), "{done}");
    assert_eq!(new.get(ADA, "my-data").await["waiting"], done["waiting"]);
    assert_eq!(new.get(BO, "my-data").await["waiting"], json!([]), "hers alone");
    let changes = new.get(ADA, "sync/changes").await.to_string();
    assert!(!changes.contains("@unmatched"), "it's for the titles of this server");

    // It's in what she takes away from here, and waits or not there.
    let (onward, _) = new.archive(ADA).await;
    let third = there(arcade(&GAMES)).await;
    let done = third.bring(ADA, &onward).await;
    assert_eq!(done["waiting"], json!([]), "{done}");
    assert_eq!(third.doc(ADA, "saves", "g1").await.unwrap()["data"], BASE64.encode(b"SRAM"));
    assert!(third.store.user_file_part(of(ADA), &digest_of(STATE), 0, 9).await.unwrap().is_some());

    // The game comes here, by another id.
    new.arcade.games.lock().unwrap().push(("n5", "Micro City", "900"));
    let said = lines(new.send(ADA, Method::POST, "my-data/match", None).await).await;
    assert_eq!(said.last().unwrap()["waiting"], json!([]), "{said:?}");
    assert_eq!(new.doc(ADA, "saves", "n5").await.unwrap()["data"], BASE64.encode(b"SRAM"));
    assert_eq!(new.get(ADA, "my-data").await["waiting"], json!([]));
}

#[tokio::test]
async fn a_plugin_that_cant_be_asked_is_named_in_the_archive() {
    let s = there(arcade(&GAMES)).await;
    s.played().await;
    s.arcade.fails.store(true, Ordering::SeqCst);
    assert_eq!(s.get(ADA, "my-data").await["unasked"][0]["plugin"], "arcade");
    let (_, files) = s.archive(ADA).await;
    let contents: Value = serde_json::from_slice(&files["palantarr.json"]).unwrap();
    assert_eq!(contents["missing"][0]["plugin"], "arcade");
    assert!(contents["missing"][0]["why"].as_str().unwrap().contains("out of order"), "{contents}");
    // What the server keeps of it is there, its bytes too.
    let docs = String::from_utf8(files["documents/arcade.jsonl"].clone()).unwrap();
    assert!(docs.contains(&BASE64.encode(b"SRAM")));
    assert!(files.values().any(|f| f == STATE));
}

#[tokio::test]
async fn an_archive_says_nothing_of_whose_it_is_or_what_they_may_do() {
    let s = there(arcade(&GAMES)).await;
    let doc = |collection: &str, key: &str| {
        json!({ "collection": collection, "key": key, "written_at": "2199-01-01T00:00:00Z", "owner": BO, "value": { "by": "ada" } })
            .to_string()
    };
    let line =
        [doc("saves", "g9"), doc("@places", "x"), doc("Not One", "x"), doc("saves", "bad\u{1}key"), "not json".into()]
            .join("\n");
    let waiting = json!({ "collection": "@unmatched", "key": "k", "written_at": "2026-03-01T00:00:00Z", "value": {
        "title": { "plugin": "arcade", "item_id": "g1" }, "why": "", "thing": { "kind": "document", "collection": "@places",
        "key": "x", "written_at": "2026-03-01T00:00:00Z", "value": {} } } })
    .to_string();
    let tags = json!([{ "tag": "ok", "media_type": "game", "scheme": "gameref", "value": "1" },
        { "tag": "x".repeat(500), "media_type": "game", "scheme": "gameref", "value": "1" }])
    .to_string();
    let contents = json!({ "format": "palantarr-my-data", "version": 1, "made_at": "2199-01-01T00:00:00Z",
        "user": { "id": BO, "name": "Bo" }, "group": "admin" })
    .to_string();
    let archive = written(&[
        ("palantarr.json", &contents),
        ("settings.json", r#"{"settings":{"theme":"dusk"},"written_at":{"theme":"2199-01-01T00:00:00Z"}}"#),
        ("tags.json", &tags),
        ("documents/arcade.jsonl", &line),
        ("documents/../../etc.jsonl", &line),
        ("documents/other-one.jsonl", &waiting),
        ("instance_settings.json", r#"{"branding":{}}"#),
    ]);
    let before = (s.get(BO, "me").await, s.get(ADA, "me").await);
    let done = s.bring(ADA, &archive).await;
    assert_eq!(done["line"], "brought", "{done}");
    assert!(s.doc(ADA, "saves", "g9").await.is_some());
    let written_at = s.store.last_change(of(ADA), "saves", "g9").await.unwrap().unwrap().written_at;
    assert!(written_at <= Utc::now(), "nothing was written tomorrow");
    assert!(s.store.stamped_settings(ADA).await.unwrap().1["theme"] <= Utc::now());
    assert_eq!(s.store.held_of(BO).await.unwrap(), [], "nothing is anyone else's");
    assert_eq!(s.store.held_of(ADA).await.unwrap().len(), 1, "and only what may be kept is");
    assert_eq!(s.get(ADA, "my-data").await["places"], 0);
    assert_eq!((s.get(BO, "me").await, s.get(ADA, "me").await), before, "nor who they are, and what they may do");
    assert_eq!(done["left_out"].as_array().unwrap().len(), 7, "{done}");
}

#[tokio::test]
async fn a_file_that_isnt_its_digests_isnt_kept() {
    let s = there(arcade(&GAMES)).await;
    let file = json!({ "sha256": digest_of(b"what it says"), "size": 12 });
    let doc = |key: &str, file: &Value| {
        json!({ "collection": "states", "key": key, "written_at": "2026-03-01T00:00:00Z", "value": { "file": file } })
            .to_string()
    };
    let gone = json!({ "sha256": digest_of(b"none"), "size": 4 });
    let files = json!([{ "sha256": file["sha256"], "size": 12, "path": "files/a" }]).to_string();
    let docs = [doc("g1", &file), doc("g2", &gone)].join("\n");
    let archive =
        written(&[CONTENTS, ("files.json", &files), ("files/a", "what it isn"), ("documents/arcade.jsonl", &docs)]);
    let done = s.bring(ADA, &archive).await;
    assert_eq!(done["added"], 0, "{done}");
    assert_eq!(done["left_out"].as_array().unwrap().len(), 2, "{done}");
    assert_eq!(s.doc(ADA, "states", "g1").await, None);
}

#[tokio::test]
async fn what_isnt_an_archive_is_said_and_only_ones_own_is_brought() {
    let s = there(arcade(&GAMES)).await;
    let failed = s.bring(ADA, b"not a zip at all, but long enough to have an end").await;
    assert_eq!(failed["line"], "failed");
    let other = s.bring(ADA, &written(&[("notes.txt", "hello")])).await;
    assert!(other["error"].as_str().unwrap().contains("isn't an archive"), "{other}");
    let newer = written(&[(
        "palantarr.json",
        r#"{"format":"palantarr-my-data","version":2,"made_at":"2026-03-05T00:00:00Z"}"#,
    )]);
    assert!(s.bring(ADA, &newer).await["error"].as_str().unwrap().contains("newer"));

    let archive = written(&[CONTENTS]);
    let half = archive.len() / 2;
    assert!(s.part(ADA, (0, archive.len()), &archive[..half]).await.status().is_success());
    let r = s.part(ADA, (half + 1, archive.len()), &archive[half + 1..]).await;
    assert_eq!(r.status(), StatusCode::CONFLICT, "a part is missing");
    let r = s.send(BO, Method::POST, "my-data/bring", None).await;
    assert_eq!(r.status(), StatusCode::NOT_FOUND, "Bo sent none");
    let r = s.part(ADA, (0, 7 << 30), b"x").await;
    assert_eq!(r.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let nobody = reqwest::get(format!("{}/api/v1/my-data/archive", s.server.ui)).await.unwrap();
    assert_eq!(nobody.status(), StatusCode::UNAUTHORIZED);
}
