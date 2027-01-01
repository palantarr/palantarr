//! End-to-end integration tests for `palantarr-plugin-tmdb-integration` against
//! a mock TMDB API v3 + TMDB Image CDN axum server.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{Duration, NaiveDate, Utc};
use palantarr_catalogue::{Catalogue, brokered};
use palantarr_plugin_tmdb_integration::{Tmdb, TmdbConfig};
use palantarr_sdk::CatalogueTitle;
use palantarr_sdk::integration::Integration;
use palantarr_sdk::{CalendarQuery, ImageSize};
use serde_json::json;

const BEARER_TOKEN: &str = "eyJhbGciOiJIUzI1NiJ9.mock_tmdb_bearer_token.signature";
const V3_API_KEY: &str = "0123456789abcdef0123456789abcdef";

#[derive(Default)]
struct MockState {
    api_calls: AtomicUsize,
    force_503: AtomicBool,
}

fn check_auth(headers: &HeaderMap, q: &BTreeMap<String, String>) -> bool {
    let bearer_ok = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v == format!("Bearer {BEARER_TOKEN}"));
    let key_ok = q.get("api_key").map(String::as_str) == Some(V3_API_KEY);
    bearer_ok || key_ok
}

fn auth_or_503(st: &MockState, headers: &HeaderMap, q: &BTreeMap<String, String>) -> Option<Response> {
    if st.force_503.load(Ordering::SeqCst) {
        return Some((StatusCode::SERVICE_UNAVAILABLE, "tmdb down").into_response());
    }
    if !check_auth(headers, q) {
        return Some(
            (StatusCode::UNAUTHORIZED, Json(json!({ "status_code": 7, "status_message": "Invalid API key" })))
                .into_response(),
        );
    }
    st.api_calls.fetch_add(1, Ordering::SeqCst);
    None
}

async fn mock_configuration(
    State(st): State<Arc<MockState>>,
    headers: HeaderMap,
    Query(q): Query<BTreeMap<String, String>>,
) -> Response {
    if let Some(r) = auth_or_503(&st, &headers, &q) {
        return r;
    }
    Json(json!({ "images": { "secure_base_url": "https://image.tmdb.org/t/p/" } })).into_response()
}

async fn mock_search_multi(
    State(st): State<Arc<MockState>>,
    headers: HeaderMap,
    Query(q): Query<BTreeMap<String, String>>,
) -> Response {
    if let Some(r) = auth_or_503(&st, &headers, &q) {
        return r;
    }
    Json(json!({
        "results": [
            {
                "id": 438631,
                "media_type": "movie",
                "title": "Dune",
                "release_date": "2021-09-15",
                "overview": "Paul Atreides arrives on Arrakis.",
                "poster_path": "/d5NXSklXo0qyIYkgV94XAgMIckC.jpg",
                "backdrop_path": "/jYEW5xZkZk2WTrdbMGAPFuBqbDc.jpg",
                "vote_average": 7.78,
                "genre_ids": [878, 12]
            },
            {
                "id": 1396,
                "media_type": "tv",
                "name": "Breaking Bad",
                "first_air_date": "2008-01-20",
                "overview": "A chemistry teacher turns to cooking meth.",
                "poster_path": "/ggFHVNu6YYI5L9pCfOacjizRGt.jpg",
                "backdrop_path": "/tsRy63Mu5cu8etL1X7ZLyf7UP1M.jpg",
                "vote_average": 8.91,
                "genre_ids": [18, 80]
            },
            {
                "id": 999,
                "media_type": "person",
                "name": "Denis Villeneuve"
            }
        ]
    }))
    .into_response()
}

async fn mock_movie_detail(
    State(st): State<Arc<MockState>>,
    Path(id): Path<u64>,
    headers: HeaderMap,
    Query(q): Query<BTreeMap<String, String>>,
) -> Response {
    if let Some(r) = auth_or_503(&st, &headers, &q) {
        return r;
    }
    if id != 438631 {
        return StatusCode::NOT_FOUND.into_response();
    }
    Json(json!({
        "id": 438631,
        "title": "Dune",
        "release_date": "2021-09-15",
        "overview": "Paul Atreides arrives on Arrakis.",
        "poster_path": "/d5NXSklXo0qyIYkgV94XAgMIckC.jpg",
        "backdrop_path": "/jYEW5xZkZk2WTrdbMGAPFuBqbDc.jpg",
        "vote_average": 7.78,
        "runtime": 155,
        "status": "Released",
        "genres": [{ "name": "Science Fiction" }, { "name": "Adventure" }],
        "external_ids": { "imdb_id": "tt1160419" },
        "images": { "logos": [{ "file_path": "/dune_logo.png", "iso_639_1": "en" }] }
    }))
    .into_response()
}

async fn mock_tv_detail(
    State(st): State<Arc<MockState>>,
    Path(id): Path<u64>,
    headers: HeaderMap,
    Query(q): Query<BTreeMap<String, String>>,
) -> Response {
    if let Some(r) = auth_or_503(&st, &headers, &q) {
        return r;
    }
    if id != 1396 {
        return StatusCode::NOT_FOUND.into_response();
    }
    Json(json!({
        "id": 1396,
        "name": "Breaking Bad",
        "first_air_date": "2008-01-20",
        "overview": "A chemistry teacher turns to cooking meth.",
        "poster_path": "/ggFHVNu6YYI5L9pCfOacjizRGt.jpg",
        "backdrop_path": "/tsRy63Mu5cu8etL1X7ZLyf7UP1M.jpg",
        "vote_average": 8.91,
        "status": "Ended",
        "genres": [{ "name": "Drama" }, { "name": "Crime" }],
        "seasons": [
            { "season_number": 0, "name": "Specials", "air_date": null },
            { "season_number": 1, "name": "Season 1", "air_date": "2008-01-20" }
        ],
        "external_ids": { "imdb_id": "tt0903747", "tvdb_id": 81189 },
        "images": { "logos": [{ "file_path": "/bb_logo.png", "iso_639_1": "en" }] }
    }))
    .into_response()
}

async fn mock_tv_season(
    State(st): State<Arc<MockState>>,
    Path((id, season)): Path<(u64, u32)>,
    headers: HeaderMap,
    Query(q): Query<BTreeMap<String, String>>,
) -> Response {
    if let Some(r) = auth_or_503(&st, &headers, &q) {
        return r;
    }
    if id == 1396 && season == 1 {
        return Json(json!({
            "episodes": [
                { "episode_number": 1, "name": "Pilot", "air_date": "2008-01-20" },
                { "episode_number": 2, "name": "Cat's in the Bag...", "air_date": "2008-01-27" }
            ]
        }))
        .into_response();
    }
    StatusCode::NOT_FOUND.into_response()
}

async fn mock_find(
    State(st): State<Arc<MockState>>,
    Path(ext_id): Path<String>,
    headers: HeaderMap,
    Query(q): Query<BTreeMap<String, String>>,
) -> Response {
    if let Some(r) = auth_or_503(&st, &headers, &q) {
        return r;
    }
    if ext_id == "tt1160419" {
        return Json(json!({ "movie_results": [{ "id": 438631, "title": "Dune" }], "tv_results": [] })).into_response();
    }
    Json(json!({ "movie_results": [], "tv_results": [] })).into_response()
}

async fn mock_list_movies(
    State(st): State<Arc<MockState>>,
    headers: HeaderMap,
    Query(q): Query<BTreeMap<String, String>>,
) -> Response {
    if let Some(r) = auth_or_503(&st, &headers, &q) {
        return r;
    }
    Json(json!({
        "results": [{
            "id": 438631,
            "title": "Dune",
            "release_date": "2026-12-15",
            "poster_path": "/d5NXSklXo0qyIYkgV94XAgMIckC.jpg",
            "vote_average": 7.8,
            "genre_ids": [878]
        }]
    }))
    .into_response()
}

async fn mock_list_tv(
    State(st): State<Arc<MockState>>,
    headers: HeaderMap,
    Query(q): Query<BTreeMap<String, String>>,
) -> Response {
    if let Some(r) = auth_or_503(&st, &headers, &q) {
        return r;
    }
    Json(json!({
        "results": [{
            "id": 1396,
            "name": "Breaking Bad",
            "first_air_date": "2026-12-20",
            "poster_path": "/ggFHVNu6YYI5L9pCfOacjizRGt.jpg",
            "vote_average": 8.9,
            "genre_ids": [18]
        }]
    }))
    .into_response()
}

async fn mock_image(Path((preset, file)): Path<(String, String)>) -> Response {
    if preset == "w500" && file == "d5NXSklXo0qyIYkgV94XAgMIckC.jpg" {
        return (StatusCode::OK, [("content-type", "image/jpeg"), ("etag", "\"p1\"")], b"POSTERJPG".as_slice())
            .into_response();
    }
    if preset == "w780" && file == "jYEW5xZkZk2WTrdbMGAPFuBqbDc.jpg" {
        return (StatusCode::OK, [("content-type", "image/jpeg")], b"BACKDROPJPG".as_slice()).into_response();
    }
    if preset == "w500" && file == "dune_logo.png" {
        return (StatusCode::OK, [("content-type", "image/png")], b"LOGOPNG".as_slice()).into_response();
    }
    StatusCode::NOT_FOUND.into_response()
}

async fn spawn_mock() -> (String, Arc<MockState>) {
    let st = Arc::new(MockState::default());
    let app = Router::new()
        .route("/3/configuration", get(mock_configuration))
        .route("/3/search/multi", get(mock_search_multi))
        .route("/3/search/movie", get(mock_list_movies))
        .route("/3/search/tv", get(mock_list_tv))
        .route("/3/movie/popular", get(mock_list_movies))
        .route("/3/movie/upcoming", get(mock_list_movies))
        .route("/3/movie/{id}", get(mock_movie_detail))
        .route("/3/tv/popular", get(mock_list_tv))
        .route("/3/tv/on_the_air", get(mock_list_tv))
        .route("/3/tv/{id}", get(mock_tv_detail))
        .route("/3/tv/{id}/season/{season}", get(mock_tv_season))
        .route("/3/find/{ext_id}", get(mock_find))
        .route("/3/trending/movie/week", get(mock_list_movies))
        .route("/3/trending/tv/week", get(mock_list_tv))
        .route("/3/discover/movie", get(mock_list_movies))
        .route("/3/discover/tv", get(mock_list_tv))
        .route("/t/p/{preset}/{file}", get(mock_image))
        .with_state(st.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (base, st)
}

#[test]
fn manifest_and_docs_are_valid() {
    let p = Tmdb::default();
    let m = p.manifest();
    assert_eq!(m.problems(), Vec::<String>::new());
    assert!(m.offers.iter().any(|o| o.capability == "catalogue.search" && o.media_types.contains(&"movie".into())));
    assert!(m.offers.iter().any(|o| o.capability == "catalogue.lookup" && o.media_types.contains(&"series".into())));
    assert!(m.offers.iter().any(|o| o.capability == "discover"));
    assert!(m.allowed_hosts.contains(&"api.themoviedb.org".to_owned()));
    assert!(m.allowed_hosts.contains(&"image.tmdb.org".to_owned()));
    assert!(p.doc_file("README.md").is_some());
}

#[tokio::test]
async fn tmdb_auth_search_lookup_parts_discover_calendar_artwork_and_cache_fallback() {
    let (base, st) = spawn_mock().await;
    let bearer_cfg = TmdbConfig {
        api_token: BEARER_TOKEN.into(),
        api_url: format!("{base}/3"),
        image_base_url: format!("{base}/t/p"),
        language: "en-US".into(),
        region: Some("US".into()),
        cache_ttl_hours: 24,
    };
    let v3_key_cfg = TmdbConfig { api_token: V3_API_KEY.into(), ..bearer_cfg.clone() };
    assert!(bearer_cfg.is_bearer_token());
    assert!(!v3_key_cfg.is_bearer_token());

    let plugin = Tmdb::default();

    // 1. Doctor check succeeds with BOTH Bearer Read Access Token and v3 API key.
    assert!(plugin.check_upstream(&bearer_cfg).await.ok);
    assert!(plugin.check_upstream(&v3_key_cfg).await.ok);

    // 2. Multi-search filters out `person` and normalizes both `movie` and `series`.
    let search_out = brokered(&plugin, &bearer_cfg, "catalogue.search", json!({ "query": "dune" })).await.unwrap();
    let items = search_out["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["media_type"], "movie");
    assert_eq!(items[0]["external_ids"]["tmdb"], "438631");
    assert_eq!(items[0]["year"], 2021);
    assert_eq!(items[0]["rating"], 7.8);
    assert_eq!(items[0]["image"], "plugin-image:poster/d5NXSklXo0qyIYkgV94XAgMIckC.jpg");
    assert_eq!(items[1]["media_type"], "series");
    assert_eq!(items[1]["external_ids"]["tmdb"], "1396");

    // 3. Movie lookup by `external_ids.imdb` resolves via `/find` and returns `imdb` + `logo`.
    let movie_res = brokered(
        &plugin,
        &bearer_cfg,
        "catalogue.lookup",
        json!({ "media_type": "movie", "external_ids": { "imdb": "tt1160419" } }),
    )
    .await
    .unwrap();
    assert_eq!(movie_res["item"]["title"], "Dune");
    assert_eq!(movie_res["item"]["external_ids"]["imdb"], "tt1160419");
    assert_eq!(movie_res["item"]["logo"], "plugin-image:logo/dune_logo.png");

    // 4. TV lookup returns `external_ids` (`tmdb`, `imdb`, `tvdb`) AND hierarchical season/episode `parts`.
    let tv_res = brokered(&plugin, &bearer_cfg, "catalogue.lookup", json!({ "id": "1396", "media_type": "series" }))
        .await
        .unwrap();
    let tv = &tv_res["item"];
    assert_eq!(tv["title"], "Breaking Bad");
    assert_eq!(tv["external_ids"]["imdb"], "tt0903747");
    assert_eq!(tv["external_ids"]["tvdb"], "81189");
    let seasons = tv["parts"].as_array().unwrap();
    assert_eq!(seasons.len(), 1);
    assert_eq!(seasons[0]["id"], "s01");
    let episodes = seasons[0]["parts"].as_array().unwrap();
    assert_eq!(episodes.len(), 2);
    assert_eq!(episodes[0]["id"], "s01e01");
    assert_eq!(episodes[0]["released"], "2008-01-20");
    assert_eq!(episodes[0]["label"], "Pilot", "its title alone: its number is beside it, for whoever names a file");

    // 5. Fresh cache hit: repeated lookup does NOT hit TMDB upstream again!
    let calls_before = st.api_calls.load(Ordering::SeqCst);
    let cached_tv = brokered(&plugin, &bearer_cfg, "catalogue.lookup", json!({ "id": "1396", "media_type": "series" }))
        .await
        .unwrap();
    assert_eq!(cached_tv["item"]["title"], "Breaking Bad");
    assert_eq!(st.api_calls.load(Ordering::SeqCst), calls_before, "fresh cache must avoid upstream TMDB calls");

    // 6. Discover returns trending/popular/upcoming lists for movies & TV.
    let disc = plugin.discover_with(&bearer_cfg, json!({})).await.unwrap();
    assert_eq!(disc["lists"].as_array().unwrap().len(), 6);

    // 7. Calendar returns both movie releases and TV airings.
    let cal = plugin
        .calendar(
            &bearer_cfg,
            CalendarQuery {
                start: NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
                end: NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
            },
        )
        .await
        .unwrap();
    assert_eq!(cal.len(), 2);
    assert!(cal.iter().any(|e| e.media_type == "movie" && e.title == "Dune"));
    assert!(cal.iter().any(|e| e.media_type == "series" && e.title == "Breaking Bad"));

    // 8. Artwork proxy streams poster, backdrop, and logo.
    let poster =
        plugin.image(&bearer_cfg, "poster/d5NXSklXo0qyIYkgV94XAgMIckC.jpg", ImageSize::Card).await.unwrap().unwrap();
    assert_eq!(poster.body, b"POSTERJPG");
    assert_eq!(poster.etag.as_deref(), Some("\"p1\""));
    let backdrop =
        plugin.image(&bearer_cfg, "backdrop/jYEW5xZkZk2WTrdbMGAPFuBqbDc.jpg", ImageSize::Card).await.unwrap().unwrap();
    assert_eq!(backdrop.body, b"BACKDROPJPG");
    let logo = plugin.image(&bearer_cfg, "logo/dune_logo.png", ImageSize::Card).await.unwrap().unwrap();
    assert_eq!(logo.body, b"LOGOPNG");

    // 9. Stale cache fallback during TMDB 503 outage + Doctor warning.
    let stale_movie: CatalogueTitle = serde_json::from_value(movie_res["item"].clone()).unwrap();
    plugin.seed_cache_entry(stale_movie, Utc::now() - Duration::hours(48));
    st.force_503.store(true, Ordering::SeqCst);

    let fallback = brokered(&plugin, &bearer_cfg, "catalogue.lookup", json!({ "id": "438631", "media_type": "movie" }))
        .await
        .unwrap();
    assert_eq!(fallback["item"]["title"], "Dune", "stale cache must serve during 503 outage");

    let doc_down = plugin.check_upstream(&bearer_cfg).await;
    assert!(!doc_down.ok);
    assert!(doc_down.message.contains("503"), "{}", doc_down.message);
    assert!(doc_down.message.contains("stale cached metadata"), "{}", doc_down.message);

    // 10. Bad credentials fail Doctor cleanly.
    st.force_503.store(false, Ordering::SeqCst);
    let bad_cfg = TmdbConfig { api_token: "bad-key".into(), ..bearer_cfg };
    let doc_bad = Tmdb::default().check_upstream(&bad_cfg).await;
    assert!(!doc_bad.ok);
    assert!(doc_bad.message.contains("401"), "{}", doc_bad.message);
}
