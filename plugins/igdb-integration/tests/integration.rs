//! End-to-end integration tests for `palantarr-plugin-igdb-integration` against
//! a mock Twitch OAuth2 + IGDB API v4 + IGDB Image CDN axum server.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::{Duration, NaiveDate, Utc};
use palantarr_catalogue::{Catalogue, brokered};
use palantarr_plugin_igdb_integration::{Igdb, IgdbConfig, escape_apicalypse};
use palantarr_sdk::CatalogueTitle;
use palantarr_sdk::integration::Integration;
use palantarr_sdk::{ArtworkLookup, ArtworkMatch, ArtworkResolveRequest, ArtworkRole, CalendarQuery, ImageSize};
use serde_json::{Value, json};

#[derive(Default)]
struct MockState {
    oauth_calls: AtomicUsize,
    igdb_calls: AtomicUsize,
    force_401_once: AtomicBool,
    force_503: AtomicBool,
    reject_oauth: AtomicBool,
}

async fn mock_oauth(
    State(st): State<Arc<MockState>>,
    Query(q): Query<std::collections::BTreeMap<String, String>>,
) -> Response {
    let n = st.oauth_calls.fetch_add(1, Ordering::SeqCst) + 1;
    if st.reject_oauth.load(Ordering::SeqCst)
        || q.get("client_id").map(String::as_str) != Some("cid")
        || q.get("client_secret").map(String::as_str) != Some("csec")
    {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "status": 401, "message": "invalid client" }))).into_response();
    }
    Json(json!({ "access_token": format!("tok-{n}"), "expires_in": 3600, "token_type": "bearer" })).into_response()
}

fn sample_game_json(id: u64, name: &str) -> Value {
    json!({
        "id": id,
        "name": name,
        "summary": "An epic open-world RPG.",
        "first_release_date": 1431993600,
        "rating": 92.6,
        "url": format!("https://www.igdb.com/games/{id}"),
        "cover": { "image_id": "co1wyy" },
        "screenshots": [{ "image_id": "sc1abc" }],
        "platforms": [{ "name": "PC" }, { "name": "PlayStation 4" }],
        "genres": [{ "name": "Role-playing (RPG)" }, { "name": "Adventure" }]
    })
}

// IGDB reads its query (Apicalypse) from the body, never the URL.
async fn mock_games(State(st): State<Arc<MockState>>, headers: HeaderMap, body: String) -> Response {
    if st.force_503.load(Ordering::SeqCst) {
        return (StatusCode::SERVICE_UNAVAILABLE, "upstream down").into_response();
    }
    if headers.get("client-id").and_then(|v| v.to_str().ok()) != Some("cid") {
        return (StatusCode::UNAUTHORIZED, "missing client-id").into_response();
    }
    if st.force_401_once.swap(false, Ordering::SeqCst) {
        return (StatusCode::UNAUTHORIZED, "token expired").into_response();
    }
    st.igdb_calls.fetch_add(1, Ordering::SeqCst);
    if body.contains("where id = 1942;") {
        return Json(json!([sample_game_json(1942, "The Witcher 3: Wild Hunt")])).into_response();
    }
    if body.contains("where id = 7;") {
        return Json(json!([{ "id": 7, "name": "Pong" }])).into_response();
    }
    if body.contains("where id = 999999;") {
        return Json(json!([])).into_response();
    }
    Json(json!([sample_game_json(1942, "The Witcher 3: Wild Hunt"), sample_game_json(119133, "Elden Ring")]))
        .into_response()
}

async fn mock_release_dates(State(st): State<Arc<MockState>>, headers: HeaderMap) -> Response {
    if st.force_503.load(Ordering::SeqCst) {
        return (StatusCode::SERVICE_UNAVAILABLE, "upstream down").into_response();
    }
    if headers.get("client-id").and_then(|v| v.to_str().ok()) != Some("cid") {
        return (StatusCode::UNAUTHORIZED, "missing client-id").into_response();
    }
    st.igdb_calls.fetch_add(1, Ordering::SeqCst);
    let ts = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap().and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
    // One release date per platform: the same game, the same day, twice.
    Json(json!([
        { "id": 7001, "date": ts, "human": "Dec 10, 2026", "game": sample_game_json(20001, "Hollow Knight: Silksong") },
        { "id": 7002, "date": ts, "human": "Dec 10, 2026", "game": sample_game_json(20001, "Hollow Knight: Silksong") }
    ]))
    .into_response()
}

async fn mock_image(Path((preset, file)): Path<(String, String)>) -> Response {
    if preset == "t_cover_big" && file == "co1wyy.jpg" {
        return (StatusCode::OK, [("content-type", "image/jpeg"), ("etag", "\"img-1\"")], b"COVERJPG".as_slice())
            .into_response();
    }
    if preset == "t_720p" && file == "sc1abc.jpg" {
        return (StatusCode::OK, [("content-type", "image/jpeg")], b"SCREENJPG".as_slice()).into_response();
    }
    StatusCode::NOT_FOUND.into_response()
}

async fn spawn_mock() -> (String, Arc<MockState>) {
    let st = Arc::new(MockState::default());
    let app = Router::new()
        .route("/oauth2/token", post(mock_oauth))
        .route("/v4/games", post(mock_games))
        .route("/v4/release_dates", post(mock_release_dates))
        .route("/images/{preset}/{file}", get(mock_image))
        .with_state(st.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (base, st)
}

#[test]
fn manifest_and_apicalypse_escaping_are_valid() {
    let p = Igdb::default();
    let m = p.manifest();
    assert_eq!(m.problems(), Vec::<String>::new());
    assert!(m.offers.iter().any(|o| o.capability == "catalogue.search"));
    assert!(m.offers.iter().any(|o| o.capability == "catalogue.lookup"));
    assert!(m.offers.iter().any(|o| o.capability == "discover"));
    assert!(m.allowed_hosts.contains(&"id.twitch.tv".to_owned()));
    assert!(m.allowed_hosts.contains(&"api.igdb.com".to_owned()));
    assert!(m.allowed_hosts.contains(&"images.igdb.com".to_owned()));
    assert!(p.doc_file("README.md").is_some());

    assert_eq!(escape_apicalypse("Witcher \"3\";\nwhere id=1\\"), "Witcher \\\"3\\\"where id=1\\\\");
}

#[tokio::test]
async fn oauth_caching_401_refresh_catalogue_calendar_discover_artwork_and_stale_cache_fallback() {
    let (base, st) = spawn_mock().await;
    let cfg = IgdbConfig {
        client_id: "cid".into(),
        client_secret: "csec".into(),
        auth_url: format!("{base}/oauth2/token"),
        api_url: format!("{base}/v4"),
        image_base_url: format!("{base}/images"),
        cache_ttl_hours: 24,
    };
    let plugin = Igdb::default();

    // 1. Healthy Doctor check acquires OAuth token once.
    let doc_ok = plugin.check_upstream(&cfg).await;
    assert!(doc_ok.ok, "{}", doc_ok.message);
    assert_eq!(st.oauth_calls.load(Ordering::SeqCst), 1);

    // 2. `catalogue.search` reuses cached OAuth token without re-authenticating.
    let search_out =
        brokered(&plugin, &cfg, "catalogue.search", json!({ "query": "witcher", "media_type": "game", "limit": 10 }))
            .await
            .unwrap();
    let items = search_out["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["id"], "1942");
    assert_eq!(items[0]["external_ids"]["igdb"], "1942");
    assert_eq!(items[0]["year"], 2015);
    assert_eq!(items[0]["release_date"], "2015-05-19");
    assert_eq!(items[0]["rating"], 9.3);
    assert_eq!(items[0]["image"], "plugin-image:cover/co1wyy");
    assert_eq!(st.oauth_calls.load(Ordering::SeqCst), 1, "token should be reused");

    // 3. Fresh cache hit: `catalogue.lookup` for 1942 (by id and external_ids.igdb) does NOT hit IGDB again!
    let calls_before = st.igdb_calls.load(Ordering::SeqCst);
    let hit_by_id =
        brokered(&plugin, &cfg, "catalogue.lookup", json!({ "id": "1942", "media_type": "game" })).await.unwrap();
    assert_eq!(hit_by_id["item"]["title"], "The Witcher 3: Wild Hunt");
    let hit_by_ext = brokered(
        &plugin,
        &cfg,
        "catalogue.lookup",
        json!({ "media_type": "game", "external_ids": { "igdb": "1942" } }),
    )
    .await
    .unwrap();
    assert_eq!(hit_by_ext["item"]["id"], "1942");
    assert_eq!(st.igdb_calls.load(Ordering::SeqCst), calls_before, "fresh cache must avoid upstream IGDB calls");

    // 4. Automatic 401 refresh: next IGDB call gets 401 once, refreshes token, and succeeds.
    st.force_401_once.store(true, Ordering::SeqCst);
    let cal = plugin
        .calendar(
            &cfg,
            CalendarQuery {
                start: NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
                end: NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
            },
        )
        .await
        .unwrap();
    assert_eq!(cal.len(), 1);
    assert_eq!(cal[0].title, "Hollow Knight: Silksong");
    // Calendar endpoint doesn't have force_401_once, so trigger on discover/games:
    let disc = plugin.discover(&cfg, json!({ "media_type": "game" })).await.unwrap();
    assert_eq!(disc["lists"].as_array().unwrap().len(), 2);
    assert_eq!(st.oauth_calls.load(Ordering::SeqCst), 2, "401 must trigger exactly one OAuth refresh");

    // 5. Artwork proxy (cover + screenshot).
    let cover = plugin.image(&cfg, "cover/co1wyy", ImageSize::Card).await.unwrap().unwrap();
    assert_eq!(cover.body, b"COVERJPG");
    assert_eq!(cover.etag.as_deref(), Some("\"img-1\""));
    let screen = plugin.image(&cfg, "screenshot/sc1abc", ImageSize::Card).await.unwrap().unwrap();
    assert_eq!(screen.body, b"SCREENJPG");

    // 6. Stale cache outage resilience: seed a stale entry (48h old > 24h TTL), force IGDB 503,
    //    and verify lookup STILL returns the cached game cleanly while Doctor reports upstream 503!
    let stale_game: CatalogueTitle = serde_json::from_value(hit_by_id["item"].clone()).unwrap();
    plugin.seed_cache_entry(stale_game, Utc::now() - Duration::hours(48));
    st.force_503.store(true, Ordering::SeqCst);

    let fallback =
        brokered(&plugin, &cfg, "catalogue.lookup", json!({ "id": "1942", "media_type": "game" })).await.unwrap();
    assert_eq!(fallback["item"]["title"], "The Witcher 3: Wild Hunt", "stale cache must serve during 503 outage");

    let doc_down = plugin.check_upstream(&cfg).await;
    assert!(!doc_down.ok);
    assert!(doc_down.message.contains("503"), "{}", doc_down.message);
    assert!(doc_down.message.contains("stale cached metadata"), "{}", doc_down.message);

    // 7. Bad credentials fail Doctor cleanly.
    st.force_503.store(false, Ordering::SeqCst);
    st.reject_oauth.store(true, Ordering::SeqCst);
    let bad_cfg = IgdbConfig { client_secret: "wrong".into(), ..cfg };
    let bad_plugin = Igdb::default();
    let doc_bad = bad_plugin.check_upstream(&bad_cfg).await;
    assert!(!doc_bad.ok);
    assert!(doc_bad.message.contains("401"), "{}", doc_bad.message);
}

#[tokio::test]
async fn the_query_goes_in_the_body_where_igdb_reads_it() {
    let (base, _) = spawn_mock().await;
    let cfg = IgdbConfig {
        client_id: "cid".into(),
        client_secret: "csec".into(),
        auth_url: format!("{base}/oauth2/token"),
        api_url: format!("{base}/v4"),
        image_base_url: format!("{base}/images"),
        cache_ttl_hours: 24,
    };
    // The fake answers no game only to a body asking for that id.
    let none = brokered(&Igdb::default(), &cfg, "catalogue.lookup", json!({ "id": "999999", "media_type": "game" }))
        .await
        .unwrap();
    assert_eq!(none["item"], Value::Null, "{none}");
}

#[tokio::test]
async fn artwork_is_a_games_cover_and_screenshot_by_its_igdb_id() {
    let (base, st) = spawn_mock().await;
    let cfg = IgdbConfig {
        client_id: "cid".into(),
        client_secret: "csec".into(),
        auth_url: format!("{base}/oauth2/token"),
        api_url: format!("{base}/v4"),
        image_base_url: format!("{base}/images"),
        cache_ttl_hours: 24,
    };
    let lookup = |media_type: &str, igdb: Option<&str>| ArtworkLookup {
        media_type: media_type.into(),
        external_ids: igdb.map(|id| [("igdb".to_owned(), id.to_owned())].into()).unwrap_or_default(),
        roles: vec![],
        ..Default::default()
    };
    let items = vec![
        lookup("game", Some("1942")),
        lookup("movie", Some("1942")),
        lookup("game", None),
        lookup("game", Some("7")),
        lookup("game", Some("999999")),
        lookup("game", Some("not-a-number")),
    ];
    let found = Igdb::default().artwork_resolve(&cfg, ArtworkResolveRequest { items }).await.unwrap();
    let cover_and_backdrop = ArtworkMatch::from(std::collections::BTreeMap::from([
        (ArtworkRole::Cover, "cover/co1wyy".into()),
        (ArtworkRole::Backdrop, "screenshot/sc1abc".into()),
    ]));
    assert_eq!(
        found,
        [
            cover_and_backdrop,
            ArtworkMatch::default(),
            ArtworkMatch::default(),
            ArtworkMatch::default(),
            ArtworkMatch::default(),
            ArtworkMatch::default()
        ],
        "one answer an item, in order: none for another media type, a game without an IGDB id, art, or a record, or an id that isn't one"
    );
    assert_eq!(st.igdb_calls.load(Ordering::SeqCst), 3, "IGDB asked of the games with an IGDB id only");

    // IGDB down: that game's lookup failed, not "no art", so it's reported
    // and asked again; the batch's others stand.
    st.force_503.store(true, Ordering::SeqCst);
    let items = vec![lookup("game", Some("not-a-number")), lookup("game", Some("1942"))];
    let found = Igdb::default().artwork_resolve(&cfg, ArtworkResolveRequest { items }).await.unwrap();
    assert_eq!(found[0], ArtworkMatch::default(), "an id that isn't one is no art");
    assert!(found[1].error.as_deref().is_some_and(|e| e.contains("503")), "{found:?}");
}

#[tokio::test]
async fn an_id_that_cant_be_igdbs_is_no_game_not_an_error() {
    // Never asked of IGDB: the address goes nowhere.
    let cfg = IgdbConfig {
        client_id: "cid".into(),
        client_secret: "csec".into(),
        auth_url: "http://127.0.0.1:9/oauth2/token".into(),
        api_url: "http://127.0.0.1:9/v4".into(),
        image_base_url: "http://127.0.0.1:9/images".into(),
        cache_ttl_hours: 24,
    };
    let none = brokered(&Igdb::default(), &cfg, "catalogue.lookup", json!({ "id": "uCity", "media_type": "game" }))
        .await
        .unwrap();
    assert_eq!(none["item"], Value::Null, "{none}");
}
