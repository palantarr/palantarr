//! An item's files, read by a plugin for a user: only with its need
//! approved, for one who may play them and whom the item's policies let,
//! a part at a time; what a source that's slow, short or gone does to it.

#![allow(clippy::unwrap_used)]

mod common;

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use async_trait::async_trait;
use common::Server;
use palantarr_sdk::{
    AppRequest, AssetRole, AssetsResponse, FromPlugin, Item, ItemRef, Manifest, MediaAsset, MediaType,
    NeededCapability, OfferedCapability, PolicyAnswer, PolicyQuery,
    runtime::{self, AssetBytes, AssetStream, Host, HostError, Plugin, PluginError, Served},
    service,
};
use serde_json::{Value, json};

const FILE: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";

/// Its one tape's files, each answering in its own way.
struct Shelf;

fn stream(from: usize, bytes: &[u8], cut: bool) -> AssetStream {
    let (to, chunks) = tokio::sync::mpsc::channel(2);
    to.try_send(Ok(bytes.to_vec())).unwrap();
    if cut {
        to.try_send(Err("the disk went".into())).unwrap();
    }
    AssetStream {
        content_range: Some(format!("bytes {from}-{}/{}", from + bytes.len() - 1, FILE.len())),
        chunks,
        ..Default::default()
    }
}

#[async_trait]
impl Plugin for Shelf {
    fn manifest(&self) -> Manifest {
        Manifest {
            media_types: vec![MediaType::new("tape", "Tapes")],
            offers: vec![OfferedCapability::new(service::LOOKUP), OfferedCapability::new(service::ASSETS)],
            ..Manifest::new("shelf", "Shelf", "1")
        }
    }

    async fn item(&self, media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        let item = || Item { id: id.into(), media_type: media_type.into(), title: "Tape".into(), ..Default::default() };
        Ok((id == "t1").then(item))
    }

    async fn assets(&self, _: &str, _: &str) -> Result<AssetsResponse, PluginError> {
        let file = |id: &str| MediaAsset::new(id, AssetRole::Primary, format!("{id}.iso"), "application/x-tape");
        let live = MediaAsset { converts: Some(Default::default()), ..file("live") };
        Ok(AssetsResponse { assets: vec![file("whole"), file("parts"), file("small"), file("cut"), live] })
    }

    async fn asset_stream(&self, id: &str, range: Option<&str>) -> Result<AssetStream, PluginError> {
        let asked = range.and_then(|r| palantarr_sdk::http::byte_range(Some(r), FILE.len() as u64).ok().flatten());
        let (from, to) = asked.map_or((0, FILE.len()), |(from, to)| (from as usize, to as usize + 1));
        Ok(match id {
            // It knows nothing of ranges.
            "whole" => AssetStream::whole(AssetBytes::new("application/x-tape", FILE.to_vec())),
            // It gives no more than 10 bytes at once.
            "small" => stream(from, &FILE[from..to.min(from + 10)], false),
            "cut" => stream(from, &FILE[from..to.min(from + 4)], true),
            _ => stream(from, &FILE[from..to], false),
        })
    }
}

/// Lets everything be seen while it's set.
struct Rules(Arc<AtomicBool>);

#[async_trait]
impl Plugin for Rules {
    fn manifest(&self) -> Manifest {
        Manifest {
            media_types: vec![MediaType::new("tape", "Tapes")],
            offers: vec![OfferedCapability::new(service::POLICY)],
            ..Manifest::new("rules", "Rules", "1")
        }
    }

    async fn policy(&self, q: PolicyQuery) -> Result<PolicyAnswer, PluginError> {
        Ok(PolicyAnswer { allowed: vec![self.0.load(Ordering::SeqCst); q.items.len()] })
    }
}

/// Reads a tape's file for whoever calls it.
struct Reader(&'static str);

fn tape(id: &str) -> FromPlugin<ItemRef> {
    FromPlugin { plugin: "shelf".into(), item: ItemRef::new("tape", id) }
}

#[async_trait]
impl Plugin for Reader {
    fn manifest(&self) -> Manifest {
        let need = NeededCapability { media_types: vec![self.0.into()], ..NeededCapability::new(service::ASSETS) };
        Manifest { needs: vec![need], ..Manifest::new("reader", "Reader", "1") }
    }

    async fn app(&self, asked: AppRequest) -> Result<Value, PluginError> {
        let host = runtime::host().unwrap();
        let (item, file) = asked.path.split_once('/').unwrap();
        if file == "list" {
            let files = host.item_files(None, &tape(item)).await?;
            return Ok(json!(files.iter().map(|f| f.id.clone()).collect::<Vec<_>>()));
        }
        let number = |k: &str| asked.query.get(k).unwrap().parse::<u64>().unwrap();
        let part = host.item_file(None, &tape(item), file, number("from"), number("len")).await?;
        Ok(json!([String::from_utf8(part.bytes).unwrap(), part.size]))
    }
}

struct Setup {
    server: Server,
    reader: Served,
    allows: Arc<AtomicBool>,
}

async fn setup(media_type: &'static str) -> Setup {
    let server = Server::start(None, false).await;
    let allows = Arc::new(AtomicBool::new(true));
    server.register(Shelf, None).await;
    server.register(Rules(allows.clone()), None).await;
    let reader = runtime::bind().await.unwrap().serve(Reader(media_type), &server.plugins, None);
    reader.host.register().await.unwrap();
    Setup { server, reader, allows }
}

impl Setup {
    /// What the reader reads as the user calling it.
    async fn read(&self, path: &str) -> (u16, Value) {
        let r = palantarr_sdk::testing::client()
            .get(format!("{}/api/v1/plugins/reader/app/{path}", self.server.ui))
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), r.json().await.unwrap_or_default())
    }

    async fn part(&self, file: &str, from: u64, len: u64) -> (u16, Value) {
        self.read(&format!("t1/{file}?from={from}&len={len}")).await
    }

    fn host(&self) -> &Host {
        &self.reader.host
    }
}

#[tokio::test]
async fn an_unapproved_plugin_reads_no_file_and_an_approved_one_reads_its_types_only() {
    let s = setup("tape").await;
    assert_eq!(s.read("t1/list").await.0, 403);
    assert_eq!(s.part("parts", 0, 4).await.0, 403);
    s.server.approve("reader", service::ASSETS).await;
    assert_eq!(s.read("t1/list").await, (200, json!(["whole", "parts", "small", "cut"])), "not what's only to play");
    assert_eq!(s.part("parts", 0, 4).await, (200, json!(["0123", 36])));

    let other = setup("book").await;
    other.server.approve("reader", service::ASSETS).await;
    assert_ne!(other.part("parts", 0, 4).await.0, 200, "it needs books only");
}

#[tokio::test]
async fn it_acts_only_for_the_user_it_was_called_for_or_keeps_something_for() {
    let s = setup("tape").await;
    s.server.approve("reader", service::ASSETS).await;
    let read = async |user| s.host().item_file(user, &tape("t1"), "parts", 0, 4).await;
    assert!(matches!(read(None).await, Err(HostError::NoCaller)), "no one it's acting for");
    assert!(read(Some("default")).await.is_err(), "it keeps nothing for them");
    let _ = s.host().store_of("default").put("for", "me", &json!({}), runtime::Expect::Any).await;
    assert!(read(Some("nobody")).await.is_err());
}

#[tokio::test]
async fn the_items_policies_are_asked_as_for_a_download() {
    let s = setup("tape").await;
    s.server.approve("reader", service::ASSETS).await;
    s.allows.store(false, Ordering::SeqCst);
    assert_ne!(s.read("t1/list").await.0, 200);
    assert_ne!(s.part("parts", 0, 4).await.0, 200);
    s.allows.store(true, Ordering::SeqCst);
    assert_eq!(s.part("parts", 0, 4).await.0, 200);
    assert_ne!(s.read("t2/parts?from=0&len=4").await.0, 200, "no such tape");
}

#[tokio::test]
async fn a_part_is_all_that_was_asked_for_whatever_its_source_gives_at_once() {
    let s = setup("tape").await;
    s.server.approve("reader", service::ASSETS).await;
    for file in ["parts", "small", "whole"] {
        assert_eq!(s.part(file, 5, 20).await, (200, json!(["56789abcdefghijklmno", 36])), "{file}");
        assert_eq!(s.part(file, 30, 100).await, (200, json!(["uvwxyz", 36])), "{file}, to its end");
        assert_ne!(s.part(file, 36, 1).await.0, 200, "{file}, past its end");
    }
    assert_ne!(s.part("live", 0, 4).await.0, 200, "converted as it plays: it has no parts");
}

#[tokio::test]
async fn a_source_that_stops_is_an_error_never_a_short_part() {
    let s = setup("tape").await;
    s.server.approve("reader", service::ASSETS).await;
    let (status, body) = s.part("cut", 0, 10).await;
    assert_ne!(status, 200, "{body}");
}

#[tokio::test]
async fn a_file_read_in_parts_is_audited_once() {
    let logs = palantarr_sdk::testing::Logs::capture();
    let s = setup("tape").await;
    s.server.approve("reader", service::ASSETS).await;
    let entries = || logs.text().lines().filter(|l| l.contains("media.read") && l.contains("by=reader")).count();
    for from in [2, 4, 6] {
        s.part("parts", from, 2).await;
    }
    assert_eq!(entries(), 1, "{}", logs.text());
}

#[tokio::test]
async fn one_who_may_not_play_it_has_nothing_read_for_them() {
    let server = Server::start(None, true).await;
    server.register(Shelf, None).await;
    let reader = runtime::bind().await.unwrap().serve(Reader("tape"), &server.plugins, None);
    reader.host.register().await.unwrap();
    let http = palantarr_sdk::testing::client();
    let as_who = async |who: &str, ask: reqwest::RequestBuilder| {
        ask.header("X-Auth-Request-Email", format!("{who}@example.com")).send().await.unwrap().status().as_u16()
    };
    let api = |path: &str| format!("{}/api/v1/{path}", server.ui);
    // Ada is first, so the admin.
    for who in ["ada", "cy"] {
        assert_eq!(as_who(who, http.get(api("me"))).await, 200);
    }
    let approved = json!({ "approved": true });
    assert!(as_who("ada", http.put(api("broker/grants/reader/assets")).json(&approved)).await < 300);
    let read = async || as_who("cy", http.get(api("plugins/reader/app/t1/parts?from=0&len=4"))).await;
    assert_eq!(read().await, 200);
    assert_eq!(as_who("ada", http.put(api("users/cy@example.com")).json(&json!({ "group": "guest" }))).await, 200);
    assert_eq!(read().await, 403);
}
