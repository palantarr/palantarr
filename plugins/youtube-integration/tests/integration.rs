#![allow(clippy::unwrap_used)]

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::IntoResponse,
    routing::{get, post},
};
use chrono::NaiveDate;
use palantarr_plugin_youtube_integration::{ChannelConfig, YouTube, YouTubeConfig};
use palantarr_sdk::{
    CalendarQuery, GRANT_HEADER, ItemRef, LibraryQuery, RequestStatus, SearchQuery, USER_HEADER,
    USER_PERMISSIONS_HEADER, http,
};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use palantarr_sdk::KEY_HEADER;
use palantarr_sdk::runtime::{Plugin, PluginError};
use palantarr_sdk::testing::everyones_library;

/// The key the mock server issued: shown on every call to the plugin, as
/// the server shows it.
fn the_key() -> &'static str {
    "yt-key"
}

const BLENDER_FEED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns:yt="http://www.youtube.com/xml/schemas/2015" xmlns:media="http://search.yahoo.com/mrss/" xmlns="http://www.w3.org/2005/Atom">
  <title>Blender Studio</title>
  <entry>
    <id>yt:video:aqz-KE-bpKQ</id>
    <yt:videoId>aqz-KE-bpKQ</yt:videoId>
    <title>Big Buck Bunny 4K</title>
    <link rel="alternate" href="https://www.youtube.com/watch?v=aqz-KE-bpKQ"/>
    <author><name>Blender Studio</name></author>
    <published>2026-10-15T14:30:00+00:00</published>
    <media:group>
      <media:thumbnail url="https://i1.ytimg.com/vi/aqz-KE-bpKQ/hqdefault.jpg"/>
      <media:description>Open movie under CC BY 3.0.</media:description>
    </media:group>
  </entry>
</feed>"#;

#[tokio::test]
async fn library_calendar_search_discover_request_and_check_against_mock_atom() {
    let app = Router::new().route("/feeds/videos.xml", get(|| async { BLENDER_FEED }));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let plugin = YouTube::default();
    let cfg = YouTubeConfig {
        channels: vec![ChannelConfig {
            name: "Blender Studio".into(),
            channel_id: "UCWWybvw9jnpOdJq_6wTHryA".into(),
            label: Some("Open Movies".into()),
            enabled: true,
        }],
        user_agent: "palantarr-test/0.1".into(),
        feed_base_url: format!("http://{addr}/feeds/videos.xml"),
        ..YouTubeConfig::default()
    };

    // Library
    let lib = everyones_library(&plugin.manifest(), || plugin.library_with(&cfg, LibraryQuery::default())).await;
    assert_eq!(lib.len(), 1);
    assert_eq!(lib[0].id, "aqz-KE-bpKQ");
    assert_eq!(lib[0].fields["channel"], "Blender Studio");

    // Calendar
    let cal = plugin
        .calendar_with(
            &cfg,
            CalendarQuery {
                start: NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(),
                end: NaiveDate::from_ymd_opt(2026, 10, 31).unwrap(),
            },
        )
        .await
        .unwrap();
    assert_eq!(cal.len(), 1);
    assert_eq!(cal[0].id, "aqz-KE-bpKQ");

    // Search
    let sr =
        plugin.search_with(&cfg, SearchQuery { q: "Bunny".into(), media_type: Some("video".into()) }).await.unwrap();
    assert_eq!(sr.len(), 1);
    assert_eq!(sr[0].item.id, "aqz-KE-bpKQ");

    // Discover
    let disc = plugin.discover_with(&cfg, json!({ "list": "recent", "limit": 5 })).await.unwrap();
    assert_eq!(disc["lists"][0]["id"], "recent");
    assert_eq!(disc["lists"][0]["items"][0]["id"], "aqz-KE-bpKQ");

    // Request (valid & invalid)
    let req_ok = plugin
        .request_with(ItemRef {
            media_type: "video".into(),
            item_id: "aqz-KE-bpKQ".into(),
            variant: None,
            parts: vec![],
        })
        .await
        .unwrap();
    assert_eq!(req_ok.status, RequestStatus::Requested);
    assert!(
        plugin
            .request_with(ItemRef {
                media_type: "video".into(),
                item_id: "bad;id".into(),
                variant: None,
                parts: vec![],
            })
            .await
            .is_err()
    );

    // Doctor check
    let check = plugin.check_channels_with(&cfg).await;
    assert!(check.ok);
    assert!(check.message.contains("1 recent video(s)"));

    // Channel validation
    assert!(ChannelConfig::from_value(&json!({ "name": "Bad", "channel_id": "bad/id" })).is_err());
}

#[tokio::test]
async fn a_videos_thumbnail_is_its_own_image_reference_streamed_from_youtube() {
    let thumbnail = |Path(id): Path<String>| async move {
        match id.as_str() {
            "aqz-KE-bpKQ" => ([(header::CONTENT_TYPE, "image/jpeg"), (header::ETAG, "\"t1\"")], "jpeg").into_response(),
            _ => StatusCode::NOT_FOUND.into_response(),
        }
    };
    let app = Router::new()
        .route("/feeds/videos.xml", get(|| async { BLENDER_FEED }))
        .route("/vi/{id}/hqdefault.jpg", get(thumbnail));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let plugin = YouTube::default();
    let cfg = YouTubeConfig {
        channels: vec![ChannelConfig {
            name: "Blender Studio".into(),
            channel_id: "UCWWybvw9jnpOdJq_6wTHryA".into(),
            label: None,
            enabled: true,
        }],
        feed_base_url: format!("http://{addr}/feeds/videos.xml"),
        thumbnail_base_url: format!("http://{addr}"),
        ..YouTubeConfig::default()
    };

    // Each view names the thumbnail as its own reference, never YouTube's link.
    let own = Some("plugin-image:video/aqz-KE-bpKQ");
    let lib = plugin.library_with(&cfg, LibraryQuery::default()).await.unwrap();
    assert_eq!(lib[0].image.as_deref(), own);
    let found = plugin.search_with(&cfg, SearchQuery::new("bunny")).await.unwrap();
    assert_eq!(found[0].item.image.as_deref(), own);
    let month = CalendarQuery {
        start: NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(),
        end: NaiveDate::from_ymd_opt(2026, 10, 31).unwrap(),
    };
    assert_eq!(plugin.calendar_with(&cfg, month).await.unwrap()[0].image.as_deref(), own);
    let disc = plugin.discover_with(&cfg, json!({ "list": "recent" })).await.unwrap();
    assert_eq!(disc["lists"][0]["items"][0]["image"].as_str(), own);

    // Streamed from YouTube's thumbnails, its ETag passed on.
    let img = plugin.image_with(&cfg, "video/aqz-KE-bpKQ").await.unwrap().unwrap();
    assert_eq!((img.content_type.as_str(), img.body.as_slice()), ("image/jpeg", b"jpeg".as_slice()));
    assert_eq!(img.etag.as_deref(), Some("\"t1\""));
    assert_eq!(plugin.image_with(&cfg, "video/gone").await.unwrap(), None);
    // A reference names one of YouTube's videos, and nothing else is fetched.
    for other in ["video/../feeds/videos.xml", "video/a/b", "video/", "channel/UCWWybvw9jnpOdJq_6wTHryA"] {
        assert_eq!(plugin.image_with(&cfg, other).await.unwrap(), None, "{other}");
    }
}

/// A manager that took a video by its id asks for its cover by it.
#[tokio::test]
async fn a_videos_thumbnail_is_its_artwork_by_its_youtube_id() {
    use palantarr_sdk::{ArtworkRole, service};
    let plugin = YouTube::default();
    let manifest = plugin.manifest();
    assert!(manifest.offers(service::ARTWORK));
    assert_eq!(manifest.artwork_schemes, ["youtube"]);
    let asked = |id: &str| json!({ "media_type": "video", "external_ids": { "youtube": id }, "roles": ["cover"] });
    let asked = json!({ "items": [asked("aqz-KE-bpKQ"), asked("not/an id")] });
    let found = plugin.artwork_resolve(serde_json::from_value(asked).unwrap()).await.unwrap();
    let cover = |i: usize| found[i].roles.get(&ArtworkRole::Cover).map(String::as_str);
    assert_eq!((cover(0), cover(1)), (Some("plugin-image:video/aqz-KE-bpKQ"), None));
}

#[tokio::test]
async fn partial_channel_failure_resilience_and_broker_ytdlp_handoff() {
    let app = Router::new().route(
        "/feeds/videos.xml",
        get(|Query(params): Query<HashMap<String, String>>| async move {
            match params.get("channel_id").map(String::as_str) {
                Some("UC_GOOD") => (StatusCode::OK, BLENDER_FEED),
                _ => (StatusCode::INTERNAL_SERVER_ERROR, "upstream error"),
            }
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let feed_addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let plugin = YouTube::default();
    let cfg = YouTubeConfig {
        channels: vec![
            ChannelConfig { name: "Good".into(), channel_id: "UC_GOOD".into(), label: None, enabled: true },
            ChannelConfig { name: "Broken".into(), channel_id: "UC_BAD".into(), label: None, enabled: true },
            ChannelConfig { name: "Disabled".into(), channel_id: "UC_OFF".into(), label: None, enabled: false },
        ],
        user_agent: "palantarr-test/0.1".into(),
        feed_base_url: format!("http://{feed_addr}/feeds/videos.xml"),
        ..YouTubeConfig::default()
    };

    // Partial failure still returns Good channel's video; disabled channel ignored
    let videos = plugin.fetch_all_videos(&cfg).await.unwrap();
    assert_eq!(videos.len(), 1);
    assert_eq!(videos[0].0.video_id, "aqz-KE-bpKQ");

    // Doctor check reports partial failure clearly
    let chk = plugin.check_channels_with(&cfg).await;
    assert!(!chk.ok);
    assert!(chk.message.contains("1/2 feeds ok"));

    // Full-stack Request -> broker `download.submit` (tag: "media-page") hand-off
    let broker_calls: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(vec![]));
    let mock_server = Router::new()
        .route("/api/v1/plugins", post(|| async { Json(json!({ "key": "yt-key", "settings_version": 1 })) }))
        .route("/api/v1/settings/plugin", get(|| async { Json(json!({ "version": 1, "values": {} })) }))
        .route(
            "/api/v1/broker/call",
            post(|State(calls): State<Arc<Mutex<Vec<Value>>>>, Json(req): Json<Value>| async move {
                calls.lock().unwrap().push(req);
                Json(json!({
                    "answers": [{
                        "plugin": "yt-dlp-integration",
                        "payload": { "ok": true, "id": "ytdlp-42", "status": "queued" }
                    }],
                    "failures": []
                }))
            }),
        )
        .with_state(broker_calls.clone());

    let s_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let s_addr = s_listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(s_listener, mock_server).await.unwrap() });

    let bound = palantarr_sdk::runtime::bind().await.unwrap();
    let base = bound.url.clone();
    let served = bound.serve(YouTube::default(), &format!("http://{s_addr}"), None);
    served.host.register().await.unwrap();

    let client = http::Client::new();
    let resp = client
        .post(format!("{base}/v1/capabilities/request"))
        .header(KEY_HEADER, the_key())
        .header(USER_HEADER, "alice")
        .header(USER_PERMISSIONS_HEADER, "request")
        .header(GRANT_HEADER, "g1")
        .json(&json!({ "media_type": "video", "item_id": "aqz-KE-bpKQ" }))
        .unwrap()
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let out: Value = resp.json().unwrap();
    assert!(out["message"].as_str().unwrap().contains("ytdlp-42"));

    let calls = broker_calls.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0]["capability"], "download.submit");
    assert_eq!(calls[0]["tag"], "media-page");
    assert_eq!(calls[0]["payload"]["url"], "https://www.youtube.com/watch?v=aqz-KE-bpKQ");

    served.stop();
}

#[tokio::test]
async fn a_channel_is_tested_by_reading_its_feed() {
    let app = Router::new()
        .route("/ok", get(|| async { BLENDER_FEED }))
        .route("/down", get(|| async { StatusCode::INTERNAL_SERVER_ERROR }))
        .route("/garbled", get(|| async { "<feed><entry>" }));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let plugin = YouTube::default();
    let at = |path: &str| YouTubeConfig {
        channels: vec![],
        user_agent: "palantarr-test/0.1".into(),
        feed_base_url: format!("http://{addr}/{path}"),
        ..YouTubeConfig::default()
    };
    let entry = json!({ "name": "Blender Studio", "channel_id": "UCWWybvw9jnpOdJq_6wTHryA" });

    let ok = plugin.test_channel_with(&at("ok"), &entry).await.unwrap();
    assert!(ok.ok, "{ok:?}");
    assert_eq!(ok.message, "Feed reachable for Blender Studio (1 recent video(s))");
    for (path, says) in [("down", "returned HTTP 500"), ("garbled", "is malformed"), ("missing", "returned HTTP 404")] {
        let failed = plugin.test_channel_with(&at(path), &entry).await.unwrap();
        assert!(!failed.ok && failed.message.contains(says), "{path}: {failed:?}");
    }

    // What isn't a channel, or isn't the channels setting, is refused before
    // anything is fetched.
    let bad = plugin.test_setting("channels", json!({ "name": "Bad", "channel_id": "bad/id" })).await;
    assert!(matches!(bad, Err(PluginError::BadRequest(_))), "{bad:?}");
    let other = plugin.test_setting("userAgent", json!("x")).await;
    assert!(matches!(other, Err(PluginError::Unsupported)), "{other:?}");
}

#[tokio::test]
async fn a_channels_last_videos_stand_while_its_feed_fails() {
    let down = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let is = down.clone();
    let feed = move || {
        let down = is.load(std::sync::atomic::Ordering::SeqCst);
        async move { (if down { StatusCode::SERVICE_UNAVAILABLE } else { StatusCode::OK }, BLENDER_FEED) }
    };
    let app = Router::new().route("/feeds/videos.xml", get(feed));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let cfg = at(&format!("http://{}", listener.local_addr().unwrap()), None);
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let october = || CalendarQuery {
        start: NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(),
        end: NaiveDate::from_ymd_opt(2026, 10, 31).unwrap(),
    };

    let plugin = YouTube::reading_every(std::time::Duration::ZERO);
    assert_eq!(plugin.calendar_with(&cfg, october()).await.unwrap().len(), 1);
    down.store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(plugin.calendar_with(&cfg, october()).await.unwrap().len(), 1, "the last ones");
    let never_read = YouTube::default().calendar_with(&cfg, october()).await.unwrap_err();
    assert!(never_read.to_string().contains("HTTP 503"), "{never_read}");
}

/// The answers YouTube's Data API gives in `search_corpus.json`: its
/// search (`search.list`) and its videos by id (`videos.list`).
fn corpus_answer(name: &str) -> Value {
    let cases: Vec<Value> = serde_json::from_str(include_str!("search_corpus.json")).unwrap();
    cases.into_iter().find(|c| c["name"] == name).unwrap()["answer"].clone()
}

/// A mock of the feeds (`feed` answers every channel) and the Data API,
/// which answers only `the-api-key`; the Data API calls it saw.
async fn mock_youtube(feed: StatusCode) -> (String, Arc<Mutex<Vec<HashMap<String, String>>>>) {
    let calls: Arc<Mutex<Vec<HashMap<String, String>>>> = Arc::default();
    let seen = calls.clone();
    let api =
        move |Path(method): Path<String>, Query(q): Query<HashMap<String, String>>, headers: header::HeaderMap| {
            let seen = seen.clone();
            async move {
                let mut call = q;
                call.insert("method".into(), method.clone());
                seen.lock().unwrap().push(call.clone());
                if headers.get("x-goog-api-key").and_then(|v| v.to_str().ok()) != Some("the-api-key") {
                    return (StatusCode::FORBIDDEN, Json(corpus_answer("an_answer_without_items_is_not_a_list")));
                }
                match (method.as_str(), call.get("id").map(String::as_str)) {
                    ("search", _) => {
                        (StatusCode::OK, Json(corpus_answer("search_list_videos_among_channels_and_playlists")))
                    }
                    ("videos", Some("Vid-Gamma03")) => {
                        (StatusCode::OK, Json(corpus_answer("videos_list_names_a_video_by_its_id_alone")))
                    }
                    _ => (StatusCode::OK, Json(corpus_answer("nothing_found"))),
                }
            }
        };
    let app = Router::new()
        .route("/feeds/videos.xml", get(move || async move { (feed, BLENDER_FEED) }))
        .route("/youtube/v3/{method}", get(api));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}"), calls)
}

fn at(base: &str, api_key: Option<&str>) -> YouTubeConfig {
    YouTubeConfig {
        channels: vec![ChannelConfig {
            name: "Blender Studio".into(),
            channel_id: "UCWWybvw9jnpOdJq_6wTHryA".into(),
            label: None,
            enabled: true,
        }],
        feed_base_url: format!("{base}/feeds/videos.xml"),
        api_base_url: format!("{base}/youtube/v3"),
        api_key: api_key.map(str::to_owned),
        ..YouTubeConfig::default()
    }
}

fn ids(found: &[palantarr_sdk::SearchResult]) -> Vec<&str> {
    found.iter().map(|r| r.item.id.as_str()).collect()
}

#[tokio::test]
async fn global_search_asks_the_data_api_with_its_key_beside_the_feeds() {
    let (base, calls) = mock_youtube(StatusCode::OK).await;
    let plugin = YouTube::default();

    let found = plugin.search_with(&at(&base, Some("the-api-key")), SearchQuery::new("bunny")).await.unwrap();
    assert_eq!(ids(&found), ["aqz-KE-bpKQ", "Vid-Alpha_01", "Vid-Beta-02"]);
    assert_eq!(found[1].item.title, "Lantern Making & the \"Night Market\"");
    assert_eq!(found[1].item.image.as_deref(), Some("plugin-image:video/Vid-Alpha_01"));
    assert_eq!(found[1].item.link.as_deref(), Some("https://www.youtube.com/watch?v=Vid-Alpha_01"));
    let calls = calls.lock().unwrap();
    assert_eq!(calls.len(), 1);
    let call = &calls[0];
    assert_eq!(call["method"], "search");
    assert_eq!((call["q"].as_str(), call["type"].as_str(), call["part"].as_str()), ("bunny", "video", "snippet"));
    assert!(!call.contains_key("key"), "the key goes in a header, never the URL");
}

#[tokio::test]
async fn without_a_key_global_search_asks_nothing_and_fails_nothing() {
    let (base, calls) = mock_youtube(StatusCode::OK).await;
    let plugin = YouTube::default();
    let found = plugin.search_with(&at(&base, None), SearchQuery::new("lantern")).await.unwrap();
    assert!(found.is_empty());
    assert!(calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_failing_feed_or_search_is_reported_not_dropped() {
    let plugin = YouTube::default();
    let (down, _) = mock_youtube(StatusCode::INTERNAL_SERVER_ERROR).await;
    let (up, _) = mock_youtube(StatusCode::OK).await;

    // Nothing answered: the feed's failure is the answer.
    let err = plugin.search_with(&at(&down, None), SearchQuery::new("bunny")).await.unwrap_err();
    assert!(err.to_string().contains("HTTP 500"), "{err}");
    let err = plugin.search_with(&at(&down, Some("wrong-key")), SearchQuery::new("bunny")).await.unwrap_err();
    assert!(err.to_string().contains("HTTP 500") && err.to_string().contains("HTTP 403"), "{err}");

    // One answered: its results, the other's failure logged.
    let found = plugin.search_with(&at(&down, Some("the-api-key")), SearchQuery::new("bunny")).await.unwrap();
    assert_eq!(ids(&found), ["Vid-Alpha_01", "Vid-Beta-02"]);
    let found = plugin.search_with(&at(&up, Some("wrong-key")), SearchQuery::new("bunny")).await.unwrap();
    assert_eq!(ids(&found), ["aqz-KE-bpKQ"]);
}

#[tokio::test]
async fn an_item_is_looked_up_never_invented() {
    let plugin = YouTube::default();
    let (down, _) = mock_youtube(StatusCode::INTERNAL_SERVER_ERROR).await;
    let (up, _) = mock_youtube(StatusCode::OK).await;

    let feed = plugin.item_with(&at(&up, None), "aqz-KE-bpKQ").await.unwrap().unwrap();
    assert_eq!(feed.title, "Big Buck Bunny 4K");
    assert_eq!(plugin.item_with(&at(&up, None), "Vid-Gamma03").await.unwrap(), None);
    let looked_up = plugin.item_with(&at(&up, Some("the-api-key")), "Vid-Gamma03").await.unwrap().unwrap();
    assert_eq!(
        (looked_up.title.as_str(), looked_up.subtitle.as_deref()),
        ("Tide Tables Explained", Some("Demo Harbour"))
    );
    assert_eq!(plugin.item_with(&at(&up, Some("the-api-key")), "Vid-Nope000").await.unwrap(), None);

    let err = plugin.item_with(&at(&down, None), "aqz-KE-bpKQ").await.unwrap_err();
    assert!(err.to_string().contains("HTTP 500"), "{err}");
}

/// A feed that counts how often it's read, answering `status` until told
/// otherwise; its base URL and the count.
async fn counted_feed(status: Arc<Mutex<StatusCode>>) -> (String, Arc<Mutex<usize>>) {
    let reads: Arc<Mutex<usize>> = Arc::default();
    let seen = reads.clone();
    let app = Router::new().route(
        "/feeds/videos.xml",
        get(move || {
            let (seen, status) = (seen.clone(), status.clone());
            async move {
                *seen.lock().unwrap() += 1;
                (*status.lock().unwrap(), BLENDER_FEED)
            }
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}"), reads)
}

#[tokio::test]
async fn a_channels_feed_is_read_once_for_a_while_however_often_its_videos_are_asked_for() {
    let plugin = YouTube::default();
    let (base, reads) = counted_feed(Arc::new(Mutex::new(StatusCode::OK))).await;
    let cfg = at(&base, None);
    let first = plugin.library_with(&cfg, LibraryQuery::default()).await.unwrap();
    for _ in 0..5 {
        assert_eq!(plugin.library_with(&cfg, LibraryQuery::default()).await.unwrap().len(), first.len());
    }
    let week = CalendarQuery {
        start: NaiveDate::from_ymd_opt(2000, 1, 1).unwrap(),
        end: NaiveDate::from_ymd_opt(2100, 1, 1).unwrap(),
    };
    plugin.calendar_with(&cfg, week).await.unwrap();
    assert_eq!(*reads.lock().unwrap(), 1, "the feed is read once, then kept");
}

#[tokio::test]
async fn a_feed_that_failed_is_asked_again_next_time() {
    let plugin = YouTube::default();
    let status = Arc::new(Mutex::new(StatusCode::INTERNAL_SERVER_ERROR));
    let (base, reads) = counted_feed(status.clone()).await;
    let cfg = at(&base, None);
    assert!(plugin.library_with(&cfg, LibraryQuery::default()).await.is_err());
    let tried = *reads.lock().unwrap();
    *status.lock().unwrap() = StatusCode::OK;
    assert!(!plugin.library_with(&cfg, LibraryQuery::default()).await.unwrap().is_empty());
    assert_eq!(*reads.lock().unwrap(), tried + 1, "a failure isn't kept");
}

/// A feed that answers `first` once, then 200.
async fn failing_once(first: StatusCode) -> (String, Arc<Mutex<usize>>) {
    let status = Arc::new(Mutex::new(first));
    let (base, reads) = counted_feed(status.clone()).await;
    let (seen, back) = (reads.clone(), status.clone());
    tokio::spawn(async move {
        while *seen.lock().unwrap() == 0 {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        *back.lock().unwrap() = StatusCode::OK;
    });
    (base, reads)
}

#[tokio::test]
async fn a_feed_youtube_is_briefly_unable_to_give_is_asked_again_at_once() {
    for first in [StatusCode::SERVICE_UNAVAILABLE, StatusCode::TOO_MANY_REQUESTS, StatusCode::BAD_GATEWAY] {
        let plugin = YouTube::default();
        let (base, reads) = failing_once(first).await;
        assert!(!plugin.library_with(&at(&base, None), LibraryQuery::default()).await.unwrap().is_empty(), "{first}");
        assert_eq!(*reads.lock().unwrap(), 2, "{first}");
    }
}

#[tokio::test]
async fn a_feed_that_is_refused_is_not_asked_again() {
    let plugin = YouTube::default();
    let (base, reads) = failing_once(StatusCode::NOT_FOUND).await;
    assert!(plugin.library_with(&at(&base, None), LibraryQuery::default()).await.is_err());
    assert_eq!(*reads.lock().unwrap(), 1);
}
