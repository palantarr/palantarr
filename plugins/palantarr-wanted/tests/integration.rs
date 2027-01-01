#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::sync::{Arc, Mutex};

use chrono::Utc;
use palantarr_manager::RssSyncSummary;
use palantarr_plugin_palantarr_wanted::{Config, Subscription, Wanted};
use palantarr_sdk::testing::FakeServer;
use palantarr_sdk::{
    BrokerRequest, BrokerResponse, CalendarQuery, Download, ImageSize, Item, ItemRef, LibraryQuery, RequestStatus,
    SearchQuery, SeedGoal, events, parse_image_ref, runtime::Plugin,
};
use serde_json::{Value, json};

fn answered(payload: &Value) -> BrokerResponse {
    serde_json::from_value(json!({ "answers": [{ "plugin": "p", "payload": payload }] })).unwrap()
}

/// A server whose broker answers `indexer.search` with `releases` and
/// the catalogue with `title`, keeping what `download.submit` is handed.
async fn server(releases: Vec<Value>, title: Option<Value>) -> (FakeServer, Arc<Mutex<Vec<BrokerRequest>>>) {
    let server = FakeServer::start().await;
    let submitted = Arc::new(Mutex::new(Vec::new()));
    let kept = submitted.clone();
    server.answer_broker(move |asked| {
        Ok(match (asked.capability.as_str(), &title) {
            ("indexer.search", _) => answered(&json!({ "results": releases })),
            ("catalogue.search", Some(t)) => answered(&json!({ "items": [t] })),
            ("catalogue.lookup", Some(t)) => answered(&json!({ "item": t })),
            ("download.submit", _) => {
                kept.lock().unwrap().push(asked.clone());
                answered(&json!({ "id": "1" }))
            }
            _ => BrokerResponse::default(),
        })
    });
    (server, submitted)
}

fn wish(id: &str) -> ItemRef {
    ItemRef { media_type: "file".into(), item_id: id.into(), ..Default::default() }
}

#[tokio::test]
async fn wishes_and_subscriptions_are_grabbed_from_the_feed_once() {
    let release = |name: &str| json!({ "title": name, "download_url": format!("https://mirror.example/{name}") });
    let feed = [
        "debian-13-netinst.iso",
        "alpine-3.21-x86_64.iso",
        "alpine-3.22-x86_64.iso",
        "alpine-3.22-aarch64.iso",
        "unrelated.iso",
    ];
    let (server, submitted) = server(feed.iter().map(|n| release(n)).collect(), None).await;
    let host = server.host();
    server
        .within(async {
            let cfg = Config {
                subscriptions: vec![Subscription {
                    media_type: "file".into(),
                    title: "Alpine".into(),
                    terms: "alpine x86_64".into(),
                }],
                seed_goal: Some(SeedGoal { ratio: Some(1.0), minutes: None }),
                ..Config::default()
            };
            let plugin = Wanted::default();

            // Search offers what was typed; requesting it makes it wanted.
            let found = plugin.search(SearchQuery::new("Debian 13 netinst")).await.unwrap();
            assert_eq!((found.len(), found[0].item.id.as_str(), found[0].in_library), (1, "Debian 13 netinst", false));
            assert_eq!(plugin.request(wish("Debian 13 netinst")).await.unwrap().status, RequestStatus::Requested);
            assert_eq!(plugin.request(wish("Debian 13 netinst")).await.unwrap().status, RequestStatus::Approved);
            let other = ItemRef { media_type: "movie".into(), ..wish("Debian 13 netinst") };
            assert_eq!(plugin.request(other).await.unwrap().status, RequestStatus::Declined);

            let summary = plugin.sync_on(&host, &cfg).await.unwrap();
            assert_eq!(summary, RssSyncSummary { releases: 5, grabbed: 3, ..Default::default() });
            let mut handed: Vec<(String, String)> = submitted
                .lock()
                .unwrap()
                .iter()
                .map(|s| (s.tag.clone().unwrap(), s.payload["url"].as_str().unwrap().to_owned()))
                .collect();
            handed.sort();
            let at = |name: &str| ("https".to_owned(), format!("https://mirror.example/{name}"));
            assert_eq!(handed, [at(feed[1]), at(feed[2]), at(feed[0])]);
            assert!(submitted.lock().unwrap().iter().all(|s| s.payload["seed_goal"] == json!({ "ratio": 1.0 })));

            // The same feed again: nothing new in it.
            assert_eq!(plugin.sync_on(&host, &cfg).await.unwrap(), RssSyncSummary::default());

            // Each grab is on the calendar, the day it was made.
            let today = Utc::now().date_naive();
            assert_eq!(plugin.calendar(CalendarQuery { start: today, end: today }).await.unwrap().len(), 3);

            // The wish's download finishing makes it available.
            let debian = submitted.lock().unwrap().iter().find(|s| s.payload["name"] == feed[0]).unwrap().clone();
            let id = debian.payload["item_id"].as_str().map(str::to_owned);
            let done = Download { id: "d".into(), media_type: Some("file".into()), item_id: id, ..Default::default() };
            plugin.on_event(done.event(events::DOWNLOAD_COMPLETED).stamped("1".into(), "dl")).await.unwrap();
            let library = plugin.library(LibraryQuery::default()).await.unwrap();
            assert!(library.iter().find(|i| i.title == "Debian 13 netinst").unwrap().available);
            let alpine = library.iter().find(|i| i.title == "Alpine").unwrap();
            assert_eq!(alpine.subtitle.as_deref(), Some("Following · 2 grabbed"));
        })
        .await;
}

#[tokio::test]
async fn a_catalogue_title_is_wanted_by_its_name() {
    let title = json!({ "id": "c1", "title": "Big Buck Bunny", "media_type": "file", "year": 2008,
        "image": "plugin-image:cover/c1" });
    let release = json!({ "title": "Big.Buck.Bunny.2008.1080p", "download_url": "https://mirror.example/bbb.mkv" });
    let (server, submitted) = server(vec![release], Some(title)).await;
    let host = server.host();
    server
        .within(async {
            let plugin = Wanted::default();
            let found = plugin.search(SearchQuery::new("bunny")).await.unwrap();
            let ids: Vec<&str> = found.iter().map(|r| r.item.id.as_str()).collect();
            assert_eq!(ids, ["c1", "bunny"]);
            // What a request of it is checked by is what was shown.
            assert!(plugin.manifest().offers("lookup"));
            let shown = plugin.item("file", "c1").await.unwrap().unwrap();
            assert_eq!(shown, Item { image: shown.image.clone(), ..found[0].item.clone() });

            assert_eq!(plugin.request(wish("c1")).await.unwrap().status, RequestStatus::Requested);
            assert_eq!(plugin.request(wish("c1")).await.unwrap().status, RequestStatus::Approved);
            let library = plugin.library(LibraryQuery::default()).await.unwrap();
            assert_eq!((library[0].id.as_str(), library[0].title.as_str()), ("c1", "Big Buck Bunny"));

            assert_eq!(plugin.sync_on(&host, &Config::default()).await.unwrap().grabbed, 1);
            assert_eq!(submitted.lock().unwrap()[0].payload["url"], "https://mirror.example/bbb.mkv");

            // Its cover is the catalogue's, passed on wherever it's shown.
            server.image("p", "cover/c1", "image/jpeg", b"bunny");
            let today = Utc::now().date_naive();
            let grabbed = plugin.calendar(CalendarQuery { start: today, end: today }).await.unwrap();
            for image in [&found[0].item.image, &shown.image, &library[0].image, &grabbed[0].image] {
                let reference = parse_image_ref(image.as_deref().unwrap()).unwrap();
                let cover = plugin.image(reference, ImageSize::Card).await.unwrap().unwrap();
                assert_eq!(cover.body, b"bunny", "{reference}");
            }
        })
        .await;
}

#[tokio::test]
async fn a_wish_and_a_subscription_of_one_title_are_kept_apart_and_each_can_go() {
    let release = |name: &str| json!({ "title": name, "download_url": format!("https://mirror.example/{name}") });
    let (server, submitted) = server(vec![release("alpine-3.22-x86_64.iso")], None).await;
    let host = server.host();
    server
        .within(async {
            let plugin = Wanted::default();
            let subscribed = Config {
                subscriptions: vec![Subscription {
                    media_type: "file".into(),
                    title: "Alpine".into(),
                    terms: "".into(),
                }],
                ..Config::default()
            };
            assert_eq!(plugin.request(wish("Alpine")).await.unwrap().status, RequestStatus::Requested);
            plugin.sync_on(&host, &subscribed).await.unwrap();
            let library = plugin.library(LibraryQuery::default()).await.unwrap();
            let subtitles: Vec<_> = library.iter().filter_map(|i| i.subtitle.clone()).collect();
            assert_eq!(library.len(), 2, "{library:?}");
            assert!(subtitles.contains(&"downloading".into()) && subtitles.contains(&"Following · 1 grabbed".into()));

            // The wish goes when removed; the subscription when its setting does.
            let removed = plugin
                .handle_capability("media.remove", json!({ "media_type": "file", "item_id": "Alpine" }))
                .await
                .unwrap();
            assert_eq!(removed["title"], "Alpine");
            assert_eq!(plugin.library(LibraryQuery::default()).await.unwrap().len(), 1);
            plugin.sync_on(&host, &Config::default()).await.unwrap();
            assert!(plugin.library(LibraryQuery::default()).await.unwrap().is_empty());
            assert_eq!(submitted.lock().unwrap().len(), 2);
            let gone = plugin.handle_capability("media.remove", json!({ "media_type": "file", "item_id": "Alpine" }));
            assert!(gone.await.is_err());
        })
        .await;
}

#[tokio::test]
async fn a_finished_download_it_started_is_handed_to_whatever_imports_its_media_type_or_it_says_nothing_does() {
    let release = |name: &str| json!({ "title": name, "download_url": format!("https://mirror.example/{name}") });
    let feed = vec![release("debian-13-netinst.iso"), release("alpine-3.22-x86_64.iso"), release("arch-2026.12.iso")];
    let server = FakeServer::start().await;
    let (submitted, handed) = (Arc::new(Mutex::new(Vec::<BrokerRequest>::new())), Arc::new(Mutex::new(Vec::new())));
    let (kept_submitted, kept_handed) = (submitted.clone(), handed.clone());
    server.answer_broker(move |asked| {
        Ok(match asked.capability.as_str() {
            "indexer.search" => answered(&json!({ "results": feed })),
            "download.submit" => {
                kept_submitted.lock().unwrap().push(asked.clone());
                answered(&json!({ "id": "1" }))
            }
            "download.import" => {
                kept_handed.lock().unwrap().push(asked.clone());
                match asked.payload["title"].as_str() {
                    // An importer takes the first; none offers to for the
                    // second; the third, one refuses.
                    Some("debian-13-netinst.iso") => answered(&json!({ "item_id": "d13", "title": "Debian 13" })),
                    Some("alpine-3.22-x86_64.iso") => BrokerResponse::default(),
                    _ => serde_json::from_value(json!({ "failures": [{ "plugin": "p", "error": "no file in it" }] }))
                        .unwrap(),
                }
            }
            _ => BrokerResponse::default(),
        })
    });
    let host = server.host();
    server
        .within(async {
            let cfg = Config {
                subscriptions: vec![Subscription {
                    media_type: "file".into(),
                    title: "Alpine".into(),
                    terms: "".into(),
                }],
                ..Config::default()
            };
            let plugin = Wanted::default();
            for title in ["Debian 13 netinst", "Arch"] {
                assert_eq!(plugin.request(wish(title)).await.unwrap().status, RequestStatus::Requested);
            }
            assert_eq!(plugin.sync_on(&host, &cfg).await.unwrap().grabbed, 3);

            let finish = |name: &str, item_id: Option<String>| {
                let done = Download {
                    id: name.into(),
                    title: name.into(),
                    status: "completed".into(),
                    media_type: Some("file".into()),
                    item_id,
                    path: Some(format!("/downloads/{name}")),
                    ..Default::default()
                };
                done.event(events::DOWNLOAD_COMPLETED).stamped("1".into(), "dl")
            };
            let item_of = |name: &str| {
                let s = submitted.lock().unwrap();
                s.iter().find(|s| s.payload["name"] == name).unwrap().payload["item_id"].as_str().map(str::to_owned)
            };
            for name in ["debian-13-netinst.iso", "alpine-3.22-x86_64.iso", "arch-2026.12.iso"] {
                plugin.on_event(finish(name, item_of(name))).await.unwrap();
            }

            // Each was handed over for its media type, as the client has
            // it, without Wanted's own id for it.
            let asked = handed.lock().unwrap().clone();
            assert_eq!(asked.len(), 3, "{asked:?}");
            assert!(asked.iter().all(|a| a.media_type.as_deref() == Some("file") && a.plugin.is_none()), "{asked:?}");
            assert_eq!(asked[0].payload["path"], "/downloads/debian-13-netinst.iso");
            assert!(asked.iter().all(|a| a.payload.get("item_id").is_none()), "{asked:?}");

            // What came of each is on its item.
            let library = plugin.library(LibraryQuery::default()).await.unwrap();
            let said = |title: &str| library.iter().find(|i| i.title == title).unwrap().subtitle.clone().unwrap();
            assert_eq!(said("Debian 13 netinst"), "done · imported by p as Debian 13");
            assert_eq!(
                said("Alpine"),
                "Following · 1 grabbed · nothing imports file: the file stays in the download folder"
            );
            assert_eq!(said("Arch"), "done · not imported: p: no file in it");

            // Heard again, or a download it didn't start: nothing handed over.
            let debian = "debian-13-netinst.iso";
            plugin.on_event(finish(debian, item_of(debian))).await.unwrap();
            plugin.on_event(finish("by-hand.iso", None)).await.unwrap();
            plugin.on_event(finish("another.iso", Some("tmdb-603".into()))).await.unwrap();
            assert_eq!(handed.lock().unwrap().len(), 3);
        })
        .await;
}

#[tokio::test]
async fn a_release_is_taken_again_only_if_its_source_was_away() {
    let release = |name: &str| json!({ "title": name, "download_url": format!("https://mirror.example/{name}") });
    let (server, submitted) = server(vec![release("debian-13.iso"), release("alpine-3.22.iso")], None).await;
    let host = server.host();
    server
        .within(async {
            let cfg = Config {
                subscriptions: vec![Subscription {
                    media_type: "file".into(),
                    title: "Alpine".into(),
                    terms: "".into(),
                }],
                ..Config::default()
            };
            let plugin = Wanted::default();
            plugin.request(wish("Debian")).await.unwrap();
            assert_eq!(plugin.sync_on(&host, &cfg).await.unwrap().grabbed, 2);
            let fail = async |source_away: bool| {
                let asked = submitted.lock().unwrap().split_off(0);
                for a in &asked {
                    let failed = Download {
                        id: "1".into(),
                        title: a.payload["name"].as_str().unwrap().into(),
                        media_type: Some("file".into()),
                        item_id: a.payload["item_id"].as_str().map(Into::into),
                        source_away,
                        ..Default::default()
                    };
                    plugin.on_event(failed.event(events::DOWNLOAD_FAILED).stamped("1".into(), "dl")).await.unwrap();
                }
            };
            fail(true).await;
            assert_eq!(plugin.sync_on(&host, &cfg).await.unwrap().grabbed, 2, "the wish's and the subscription's");
            assert_eq!(plugin.sync_on(&host, &cfg).await.unwrap().grabbed, 0, "being fetched");
            fail(false).await;
            assert_eq!(plugin.sync_on(&host, &cfg).await.unwrap().grabbed, 0, "they failed for themselves");
        })
        .await;
}
