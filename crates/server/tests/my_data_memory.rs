//! An archive anyone may have written takes no more memory than it may,
//! whatever it unpacks to; and one of an account as large as they come is
//! read. Nor does anything that reads a user's own things back, however much
//! of theirs there is. In a process of its own, one test at a time:
//! everything's counted.

#![allow(clippy::unwrap_used)]

mod common;

use std::io::{Cursor, Write as _};

use std::sync::Arc;

use common::arcade::{ADA, Arcade, GAMES, There, arcade, at, on, there};
use palantarr_sdk::{
    DocQuery, Manifest, UserFile,
    runtime::{self, Host, Plugin},
    testing::memory::Counting,
};
use palantarr_server::file_sets::FileSets;
use palantarr_store::{
    Store,
    plugin_data::Scope,
    user_files::{FileLimits, LISTED_MAX_BYTES, digest_of},
};
use reqwest::Method;
use serde::de::IgnoredAny;
use serde_json::{Value, json};

#[global_allocator]
static COUNTING: Counting = Counting;

/// One test's turn: the other's would be counted with it.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const MIB: usize = 1 << 20;
/// The most that bringing one back may take: well within what the chart
/// gives the server (512 MiB). The plugin asked is in this process too, and
/// what it holds is in it.
const MOST: usize = 320 * MIB;
/// What's sent is smaller than this, so that it's what it unpacks to that counts.
const SENT: usize = 20 * MIB;

type File = (&'static str, String);

fn about() -> File {
    ("palantarr.json", r#"{"format":"palantarr-my-data","version":1,"made_at":"2026-03-05T00:00:00Z"}"#.into())
}

fn zipped(files: &[File]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
    for (name, body) in files {
        zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// JSON values that take most for their length, about `long` bytes of them.
fn dense(long: usize) -> [String; 2] {
    [r#"{"":0}"#, "[0]"].map(|one| format!("[{}]", vec![one; long / (one.len() + 1)].join(",")))
}

/// A list of `one`s, `long` bytes of them at most and `many`.
fn list(many: usize, long: usize, one: impl Fn(usize) -> String) -> String {
    let (mut all, mut bytes) = (vec![], 0);
    for n in 0..many {
        let one = one(n);
        bytes += one.len() + 1;
        if bytes > long {
            break;
        }
        all.push(one);
    }
    format!("[{}]", all.join(","))
}

/// Each file the format names, with what takes most of what it may hold.
fn hostile() -> Vec<(&'static str, Vec<File>)> {
    let ids = |many: usize| (0..many).map(|n| format!(r#""{n:x}":"""#)).collect::<Vec<_>>().join(",");
    let ids = ids(5000);
    let item = |n: usize| format!(r#""plugin":"a","media_type":"b","item_id":"{n}""#);
    let mut all = vec![];
    for dense in dense(MIB - 100) {
        all.push(("settings.json", vec![about(), ("settings.json", format!(r#"{{"settings":{{"a":{dense}}}}}"#))]));
        let doc =
            |key| format!(r#"{{"collection":"c","key":"{key}","written_at":"2026-03-05T00:00:00Z","value":{dense}}}"#);
        let lines = [doc("a"), doc("b"), doc("c")].join("\n");
        all.push(("documents", vec![about(), ("documents/gone.jsonl", lines.clone())]));
        all.push(("documents here", vec![about(), ("documents/arcade.jsonl", lines.clone())]));
        let of = r#"{"item":{"plugin":"arcade","media_type":"game","item_id":"g1"},"#;
        all.push((
            "records",
            vec![about(), ("records/arcade.jsonl", lines.replace(r#"{"collection""#, &format!(r#"{of}"collection""#)))],
        ));
        let more = format!(r#"{},"more":{}}}"#, about().1.trim_end_matches('}'), vec![dense; 15].join(r#","more":"#));
        all.push(("palantarr.json", vec![("palantarr.json", more)]));
    }
    let small = list(200_000, 63 * MIB, |n| format!(r#"{{{},"title":"{n}"}}"#, item(n)));
    let long = "x".repeat(200);
    let long = list(200_000, 63 * MIB, |n| format!(r#"{{{},"title":"{long}{n}"}}"#, item(n)));
    // Read one at a time, and held as they came: more would only take longer.
    let full = list(200_000, 8 * MIB, |n| format!(r#"{{{},"external_ids":{{{ids}}}}}"#, item(n)));
    let tags =
        list(200_000, 8 * MIB, |_| format!(r#"{{"tag":"","media_type":"","scheme":"","value":"","x":{{{ids}}}}}"#));
    let places = list(200_000, 8 * MIB, |n| format!(r#"{{{},"external_ids":{{{ids}}}}}"#, item(n)));
    let files = list(200_000, 63 * MIB, |n| format!(r#"{{"sha256":"{n:064}","size":1,"path":"{n:0200}"}}"#));
    for titles in [small, long, full] {
        all.push(("titles.json", vec![about(), ("titles.json", titles)]));
    }
    all.push(("tags.json", vec![about(), ("tags.json", tags)]));
    all.push(("places.json", vec![about(), ("places.json", places)]));
    all.push(("files.json", vec![about(), ("files.json", files)]));
    all
}

/// An account as large as they come: every list near what it may be.
fn honest() -> Vec<File> {
    let titles = list(190_000, 60 * MIB, |n| {
        let game = if n == 100 { 900 } else { n + 1000 };
        let ids = format!(r#"{{"gameref":"{game}","other":"tt{n:08}"}}"#);
        json!({ "plugin": "arcade", "media_type": "game", "item_id": format!("t{n}"), "title": format!("The Long Title of {n}"),
            "external_ids": serde_json::from_str::<Value>(&ids).unwrap() })
        .to_string()
    });
    let files = list(190_000, 60 * MIB, |n| {
        json!({ "sha256": format!("{n:064}"), "size": 1, "path": format!("files/The Long Title of {n}/{n}.srm") })
            .to_string()
    });
    let text = "a note of theirs, ".repeat(MIB / 20);
    let note =
        json!({ "collection": "prefs", "key": "all", "written_at": "2026-03-05T00:00:00Z", "value": { "note": text } });
    let place = json!([{ "plugin": "arcade", "media_type": "game", "item_id": "t100", "title": "The Long Title of 100",
        "position": 0.5, "reached_at": "2026-03-04T00:00:00Z", "external_ids": { "gameref": "900" } }]);
    let settings =
        json!({ "settings": { "layout": "x".repeat(400_000) }, "written_at": { "layout": "2026-03-04T00:00:00Z" } });
    vec![
        about(),
        ("titles.json", titles),
        ("files.json", files),
        ("places.json", place.to_string()),
        ("settings.json", settings.to_string()),
        ("documents/arcade.jsonl", format!("{note}\n")),
    ]
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn whatever_an_archive_unpacks_to_it_takes_no_more_than_it_may() {
    let _turn = TURN.lock().await;
    let mut over = vec![];
    let account = zipped(&honest());
    for (what, files) in hostile() {
        let archive = zipped(&files);
        drop(files);
        assert!(archive.len() < SENT, "{what}: {} KiB sent", archive.len() >> 10);
        let s = there(arcade(&GAMES)).await;
        let before = Counting::from_here();
        let done = s.bring(ADA, &archive).await;
        let most = (Counting::most() - before) / MIB;
        eprintln!("{what}: {} KiB, {most} MiB: {:.200}", archive.len() >> 10, done.to_string());
        if most * MIB > MOST {
            over.push(format!("{what}: {most} MiB"));
        }
    }
    let s = there(arcade(&GAMES)).await;
    let before = Counting::from_here();
    let done = s.bring(ADA, &account).await;
    let most = (Counting::most() - before) / MIB;
    eprintln!("an account: {} KiB, {most} MiB: {:.300}", account.len() >> 10, done.to_string());
    assert_eq!(
        (&done["line"], &done["added"], &done["left_out"]),
        (&json!("brought"), &json!(3), &json!([])),
        "{done}"
    );
    assert_eq!(s.get(ADA, "progress/arcade/game/g1").await["items"][0]["position"], json!(0.5));
    assert!(most * MIB <= MOST && over.is_empty(), "an account {most} MiB; {over:?}");
}

// --- What's here ---

/// A user's things that are read together are held to a limit
/// ([`LISTED_MAX_BYTES`]); this test holds them to a part of it, and what
/// reading them takes to the same part of [`MOST`].
const PART: usize = 16;

/// Keeps notes: what a user has of it is read by it alone.
struct Notes;

#[async_trait::async_trait]
impl Plugin for Notes {
    fn manifest(&self) -> Manifest {
        Manifest::new("notes", "Notes", "1")
    }
}

const NOTES: Scope = Scope { plugin: "notes", owner: ADA };

/// Writes places, tags and the like of `ADA`'s, `one` after another, until
/// there may be no more: how many there are.
async fn filled(one: impl AsyncFn(usize) -> palantarr_store::Result<()>) -> usize {
    for n in 0.. {
        if let Err(e) = one(n).await {
            assert!(e.to_string().contains("as many"), "{e}");
            return n;
        }
    }
    unreachable!()
}

async fn put(store: &Store, plugin: &str, collection: &str, key: &str, text: &str) -> palantarr_store::Result<()> {
    store.put_text(Scope { plugin, owner: ADA }, collection, key, text, at(1), None).await.map(|v| _ = v.unwrap())
}

fn place(n: usize, more: &str) -> String {
    format!(r#"{{"user":"{ADA}","media_type":"game","item_id":"{n}","finished":true{more}}}"#)
}

/// As much of a user's as there may be, in each way it's kept.
async fn fill(what: &str, store: &Store) -> usize {
    let ids = (0..32).map(|n| format!(r#""{n:x}":"{n}""#)).collect::<Vec<_>>().join(",");
    let ids = format!(r#","external_ids":{{{ids}}}"#);
    let note = |one: &str| format!("[{}]", vec![one; (MIB - 100) / (one.len() + 1)].join(","));
    match what {
        "places" => filled(async |n| put(store, "arcade", "@places", &n.to_string(), &place(n, "")).await).await,
        "places with ids" => {
            filled(async |n| put(store, "arcade", "@places", &n.to_string(), &place(n, &ids)).await).await
        }
        "tags" => {
            filled(async |n| {
                let id = [(format!("s{n}"), n.to_string())].into();
                store.put_user_tag(ADA, &format!("m{}", n % 1000), &id, &format!("t{n}")).await.map(drop)
            })
            .await
        }
        "collections" => filled(async |n| put(store, &format!("gone{n}"), "c", "k", "0").await).await,
        "files" => {
            filled(async |n| {
                let bytes = n.to_string().into_bytes();
                let file = UserFile { sha256: digest_of(&bytes), size: bytes.len() as u64 };
                store.add_to_user_file(NOTES, &file, 0, bytes).await?.map_err(palantarr_store::StoreError::NoRoom)?;
                put(store, "notes", "files", &n.to_string(), &json!({ "file": file }).to_string()).await
            })
            .await
        }
        "dense documents" => {
            for (n, one) in ["[0]", r#"{"":0}"#].iter().cycle().take(12).enumerate() {
                put(store, "notes", "notes", &format!("{n:03}"), &note(one)).await.unwrap();
            }
            12
        }
        _ => {
            let long = json!({ "text": "x".repeat(MIB - 100) }).to_string();
            for n in 0..200 {
                put(store, "notes", "notes", &format!("{n:03}"), &long).await.unwrap();
            }
            200
        }
    }
}

/// Reads `path` to its end, holding none of it: how much there was.
async fn drained(s: &There, path: &str) -> usize {
    let mut r = s.send(ADA, Method::GET, path, None).await;
    assert!(r.status().is_success(), "{path}: {}", r.status());
    let mut read = 0;
    while let Some(part) = r.chunk().await.unwrap() {
        read += part.len();
    }
    read
}

/// What's read of a page of changes.
#[derive(serde::Deserialize)]
struct Next {
    next: Value,
    more: bool,
}

/// Every way what's a user's is read here, each page of it.
async fn read(s: &There, notes: &Host, way: &str) {
    let mine = notes.store_of(ADA);
    match way {
        "sync/changes" => {
            let mut since = json!(0);
            loop {
                let r = s.send(ADA, Method::GET, &format!("sync/changes?limit=500&since={since}"), None).await;
                let page: Next = serde_json::from_slice(&r.bytes().await.unwrap()).unwrap();
                since = page.next;
                if !page.more {
                    return;
                }
            }
        }
        "a plugin's list" => {
            let mut after = None;
            loop {
                let page = mine.list::<IgnoredAny>("notes", after.as_deref(), Some(500)).await.unwrap();
                after = page.next;
                if after.is_none() {
                    return;
                }
            }
        }
        "a plugin's query" => {
            let q = DocQuery::default().limit(500);
            let all = mine.query_all::<IgnoredAny>("notes", &q).await.unwrap().len();
            assert_eq!(u64::try_from(all).unwrap(), mine.count("notes", &q).await.unwrap(), "every page of it");
        }
        "a plugin's query of a field" => {
            let q = DocQuery { fields: vec!["title".into()], ..DocQuery::default().limit(500) };
            mine.query_all::<IgnoredAny>("notes", &q).await.unwrap();
        }
        path => _ = drained(s, path).await,
    }
}

const WAYS: [&str; 10] = [
    "my-data",
    "my-data/archive",
    "sync/changes",
    "tags",
    "progress/arcade/game/g1",
    "library/page?shelf=in_progress",
    "library/page",
    "a plugin's list",
    "a plugin's query",
    "a plugin's query of a field",
];

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn however_much_is_a_users_reading_it_takes_no_more_than_it_may() {
    let _turn = TURN.lock().await;
    let mut over = vec![];
    for what in ["places", "places with ids", "tags", "collections", "files", "dense documents", "long documents"] {
        // A file is one on the disk too: fewer of them.
        let part = if what == "files" { 4 * PART } else { PART };
        let limits = FileLimits { listed: LISTED_MAX_BYTES / part as u64, ..FileLimits::default() };
        let store = Store::in_memory().await.unwrap().limiting_files(limits);
        let many = fill(what, &store).await;
        let s: There = on(store, Arcade::clone(&arcade(&GAMES)), FileSets::default()).await;
        let url = common::spawn(runtime::router(Arc::new(Notes))).await;
        let notes = Host::new(&s.server.plugins, &url, None);
        notes.register().await.unwrap();
        let most = if what.ends_with("documents") { MOST } else { MOST / part };
        for way in WAYS {
            let before = Counting::from_here();
            read(&s, &notes, way).await;
            let took = Counting::most() - before;
            eprintln!("{many} {what}, {way}: {} MiB", took / MIB);
            if took > most {
                over.push(format!("{what}, {way}: {} MiB of {}", took / MIB, most / MIB));
            }
        }
    }
    assert!(over.is_empty(), "{over:#?}");
}
