#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    routing::{get, post},
};
use palantarr_plugin_kavita_integration::{Kavita, KavitaConfig};
use palantarr_sdk::integration::{Assets, Datasets, Integration, Views, Watching};
use palantarr_sdk::{FillData, ImageSize, LibraryQuery, SearchQuery, runtime::PluginError};
use serde_json::json;
use tokio::net::TcpListener;

struct MockKavitaState {
    auth_calls: AtomicUsize,
    /// When true, the first authenticated request returns 401 to verify automatic JWT refresh.
    force_first_401: AtomicBool,
    /// When true, a series' metadata isn't answered.
    metadata_down: AtomicBool,
    /// How many times every series was asked for.
    lists: AtomicUsize,
}

fn check_bearer(headers: &HeaderMap, st: &MockKavitaState) -> Result<(), StatusCode> {
    let auth = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).unwrap_or("");
    if !auth.starts_with("Bearer jwt-") {
        return Err(StatusCode::UNAUTHORIZED);
    }
    if st.force_first_401.swap(false, Ordering::SeqCst) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok(())
}

/// Sign-in, the libraries and every series in them.
fn library_routes() -> Router<Arc<MockKavitaState>> {
    Router::new()
        .route(
            "/api/Plugin/authenticate",
            post(|State(st): State<Arc<MockKavitaState>>, Query(q): Query<HashMap<String, String>>| async move {
                if q.get("apiKey").map(String::as_str) != Some("secret-kavita-key") {
                    return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "bad key" })));
                }
                let n = st.auth_calls.fetch_add(1, Ordering::SeqCst) + 1;
                (StatusCode::OK, Json(json!({ "token": format!("jwt-{n}") })))
            }),
        )
        .route(
            "/api/Library/libraries",
            get(|State(st): State<Arc<MockKavitaState>>, headers: HeaderMap| async move {
                if let Err(code) = check_bearer(&headers, &st) {
                    return (code, Json(json!([])));
                }
                (
                    StatusCode::OK,
                    Json(json!([
                        { "id": 1, "name": "Manga", "type": 0 },
                        { "id": 2, "name": "Comics", "type": 1 },
                        { "id": 3, "name": "Novels", "type": 2 }
                    ])),
                )
            }),
        )
        .route(
            "/api/Series/all-v2",
            post(
                |State(st): State<Arc<MockKavitaState>>,
                 headers: HeaderMap,
                 Query(q): Query<HashMap<String, String>>,
                 Json(filter): Json<serde_json::Value>| async move {
                    if let Err(code) = check_bearer(&headers, &st) {
                        return (code, HeaderMap::new(), Json(json!([])));
                    }
                    st.lists.fetch_add(1, Ordering::SeqCst);
                    let mut all = every_series();
                    // No rating is in the list: only a filter goes by one.
                    let by = filter.get("statements").map(|s| &s[0]);
                    if let Some(by) = by.filter(|by| by["field"] == 20) {
                        assert_eq!((&by["comparison"], &by["value"]), (&json!(1), &json!("0")), "read at all");
                        all.as_array_mut().unwrap().retain(|s| s["pagesRead"] != 0);
                    } else if let Some(by) = by {
                        assert_eq!((&by["field"], &by["comparison"]), (&json!(4), &json!(0)), "its age rating is");
                        let rated = RATED
                            .iter()
                            .filter(|(_, rating)| by["value"].as_str() == Some(rating.to_string().as_str()));
                        let ids: Vec<i64> = rated.map(|(id, _)| *id).collect();
                        all.as_array_mut().unwrap().retain(|s| ids.contains(&s["id"].as_i64().unwrap()));
                    }
                    paged(&q, &all)
                },
            ),
        )
}

/// What Kavita holds.
fn every_series() -> serde_json::Value {
    json!([
        {
            "id": 10,
            "name": "One Piece",
            "libraryId": 1,
            "libraryName": "Manga",
            "pages": 200,
            "pagesRead": 200,
            "format": 1,
            "latestReadDate": "2026-10-20T18:00:00"
        },
        {
            "id": 20,
            "name": "Saga",
            "libraryId": 2,
            "libraryName": "Comics",
            "pages": 150,
            "pagesRead": 40,
            "format": 1,
            "lastChapterAdded": "2026-10-18T10:00:00"
        },
        {
            "id": 30,
            "name": "Dune",
            "libraryId": 3,
            "libraryName": "Novels",
            "pages": 500,
            "pagesRead": 0,
            "format": 3
        }
    ])
}

fn has_series(id: &str) -> bool {
    every_series().as_array().unwrap().iter().any(|s| s["id"].as_i64() == id.parse().ok())
}

/// The series rated, each with Kavita's number for its age rating.
const RATED: [(i64, i32); 2] = [(20, 10), (30, 8)];

/// The age ratings in use, as `libraryIds` asks for them.
fn rating_routes() -> Router<Arc<MockKavitaState>> {
    Router::new().route(
        "/api/Metadata/age-ratings",
        get(|Query(q): Query<HashMap<String, String>>| async move {
            assert_eq!(q["libraryIds"], "1,2,3");
            Json(json!([
                { "value": 0, "title": "Unknown" },
                { "value": 8, "title": "Teen" },
                { "value": 10, "title": "Mature 17+" }
            ]))
        }),
    )
}

/// A page of `all` as Kavita answers one: the page asked for (`PageNumber`
/// from 1, `PageSize`; everything when neither is given) and its
/// `Pagination` header.
fn paged(q: &HashMap<String, String>, all: &serde_json::Value) -> (StatusCode, HeaderMap, Json<serde_json::Value>) {
    let all = all.as_array().unwrap();
    let total = all.len();
    let size = q.get("PageSize").map_or(total, |s| s.parse().unwrap());
    let number: usize = q.get("PageNumber").map_or(1, |s| s.parse().unwrap());
    let page: Vec<_> = all.iter().skip((number - 1) * size).take(size).collect();
    let pagination = json!({
        "currentPage": number,
        "itemsPerPage": size,
        "totalItems": total,
        "totalPages": total.div_ceil(size.max(1)),
    });
    let mut headers = HeaderMap::new();
    headers.insert("pagination", pagination.to_string().parse().unwrap());
    (StatusCode::OK, headers, Json(json!(page)))
}

/// One series, its metadata, search, and the home lists.
fn series_routes() -> Router<Arc<MockKavitaState>> {
    Router::new()
        .route(
            "/api/Series/{id}",
            get(|State(st): State<Arc<MockKavitaState>>, headers: HeaderMap, Path(id): Path<i64>| async move {
                if let Err(code) = check_bearer(&headers, &st) {
                    return (code, Json(json!({})));
                }
                let there = every_series().as_array().unwrap().iter().find(|s| s["id"] == id).cloned();
                match there {
                    Some(series) => (StatusCode::OK, Json(series)),
                    None => (StatusCode::NOT_FOUND, Json(json!({}))),
                }
            }),
        )
        .route(
            "/api/Series/metadata",
            get(|State(st): State<Arc<MockKavitaState>>, headers: HeaderMap| async move {
                if let Err(code) = check_bearer(&headers, &st) {
                    return (code, Json(json!({})));
                }
                if st.metadata_down.load(Ordering::SeqCst) {
                    return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({})));
                }
                (
                    StatusCode::OK,
                    Json(json!({
                        "summary": "Desert planet epic",
                        "ageRating": 8,
                        "releaseYear": 1965,
                        "genres": [{ "title": "Sci-Fi" }],
                        "writers": [{ "name": "Ann One" }],
                        "pencillers": [{ "name": "Bo Two" }],
                        "inkers": [{ "name": "Cy Three" }, { "name": "Bo Two" }],
                        "publishers": [{ "name": "Hollow Press" }]
                    })),
                )
            }),
        )
        .route(
            "/api/Search/search",
            get(|State(st): State<Arc<MockKavitaState>>, headers: HeaderMap| async move {
                if let Err(code) = check_bearer(&headers, &st) {
                    return (code, Json(json!({})));
                }
                (
                    StatusCode::OK,
                    Json(json!({
                        "series": [{
                            "seriesId": 30,
                            "name": "Dune",
                            "libraryId": 3,
                            "libraryName": "Novels",
                            "format": 3
                        }]
                    })),
                )
            }),
        )
        .route(
            "/api/Series/recently-added-v2",
            post(|State(st): State<Arc<MockKavitaState>>, headers: HeaderMap| async move {
                if let Err(code) = check_bearer(&headers, &st) {
                    return (code, Json(json!([])));
                }
                (
                    StatusCode::OK,
                    Json(json!([{ "id": 10, "name": "One Piece", "libraryId": 1, "libraryName": "Manga" }])),
                )
            }),
        )
        .route(
            "/api/Series/on-deck",
            post(|State(st): State<Arc<MockKavitaState>>, headers: HeaderMap| async move {
                if let Err(code) = check_bearer(&headers, &st) {
                    return (code, Json(json!([])));
                }
                (StatusCode::OK, Json(json!([{ "id": 20, "name": "Saga", "libraryId": 2, "libraryName": "Comics" }])))
            }),
        )
}

/// A series' cover and its archive.
fn file_routes() -> Router<Arc<MockKavitaState>> {
    Router::new()
        .route(
            "/api/image/series-cover",
            get(|Query(q): Query<HashMap<String, String>>| async move {
                let there = has_series(&q["seriesId"]);
                let code = if there { StatusCode::OK } else { StatusCode::NOT_FOUND };
                (code, [(header::CONTENT_TYPE, "image/jpeg")], vec![0xFF, 0xD8, 0xFF])
            }),
        )
        .route(
            "/api/Download/series",
            get(
                |State(st): State<Arc<MockKavitaState>>,
                 headers: HeaderMap,
                 Query(q): Query<HashMap<String, String>>| async move {
                    if let Err(code) = check_bearer(&headers, &st) {
                        return (code, [(header::CONTENT_TYPE, "application/zip")], vec![]);
                    }
                    if !has_series(&q["seriesId"]) {
                        return (StatusCode::NOT_FOUND, [(header::CONTENT_TYPE, "application/zip")], vec![]);
                    }
                    (StatusCode::OK, [(header::CONTENT_TYPE, "application/zip")], b"PK\x03\x04zipdata".to_vec())
                },
            ),
        )
}

async fn start_mock_kavita(state: Arc<MockKavitaState>) -> String {
    let app = Router::new()
        .merge(library_routes())
        .merge(rating_routes())
        .merge(series_routes())
        .merge(file_routes())
        .with_state(state);

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

#[tokio::test]
async fn kavita_full_contract_with_jwt_401_refresh() {
    let st = Arc::new(MockKavitaState {
        auth_calls: AtomicUsize::new(0),
        force_first_401: AtomicBool::new(true),
        metadata_down: false.into(),
        lists: 0.into(),
    });
    let url = start_mock_kavita(st.clone()).await;
    let cfg = KavitaConfig { url, key: "secret-kavita-key".into(), public_url: Some("https://kavita.example".into()) };
    let plugin = Kavita::default();

    // Library triggers initial auth + 401 refresh -> succeeds seamlessly!
    let all = plugin.library(&cfg, LibraryQuery::default()).await.unwrap();
    assert_eq!(all.len(), 3);
    assert!(st.auth_calls.load(Ordering::SeqCst) >= 2, "expected 401 JWT refresh");
    assert_eq!(all[0].media_type, "manga");
    assert_eq!(all[0].link.as_deref(), Some("https://kavita.example/library/1/series/10"));
    assert_eq!(all[1].media_type, "comic");
    assert_eq!(all[2].media_type, "book");
    let ages = |items: &[palantarr_sdk::Item]| -> Vec<Option<u32>> {
        items.iter().map(|i| i.content_rating.as_ref().and_then(|r| r.min_age)).collect()
    };
    assert_eq!(ages(&all), [None, Some(17), Some(13)]);
    assert_eq!(all[1].content_rating.as_ref().unwrap().label.as_deref(), Some("Mature 17+"));

    // Filtered library
    let books = plugin.library(&cfg, LibraryQuery::of("book")).await.unwrap();
    assert_eq!(books.len(), 1);
    assert_eq!(books[0].title, "Dune");

    // Search
    let sr = plugin.search(&cfg, SearchQuery::new("Dune")).await.unwrap();
    assert_eq!(sr.len(), 1);
    assert_eq!(sr[0].item.id, "30");
    assert_eq!(ages(&[sr[0].item.clone()]), [Some(13)]);

    // Lookup enriches with metadata
    let item = plugin.item(&cfg, "book", "30").await.unwrap().unwrap();
    assert_eq!(item.overview.as_deref(), Some("Desert planet epic"));
    assert_eq!(ages(std::slice::from_ref(&item)), [Some(13)]);
    // Without its metadata there's no saying it has no rating.
    st.metadata_down.store(true, Ordering::SeqCst);
    assert!(plugin.item(&cfg, "book", "30").await.is_err());
    assert!(plugin.asset(&cfg, "meta:30", None).await.is_err());
    st.metadata_down.store(false, Ordering::SeqCst);
    assert_eq!(item.fields["year"], 1965);
    assert_eq!(item.fields["author"], json!(["Ann One"]));
    assert_eq!(item.fields["artist"], json!(["Bo Two", "Cy Three"]), "its pencillers and inkers, once each");
    assert_eq!((&item.fields["publisher"], &item.fields["genre"]), (&json!(["Hollow Press"]), &json!(["Sci-Fi"])));
    let declared = &plugin.manifest().media_types.into_iter().find(|t| t.id == "book").unwrap().fields;
    assert!(item.fields.keys().all(|k| declared.iter().any(|d| d.id == *k)), "{:?}", item.fields);

    // Artwork proxy
    // Its image, as the server asks for it by the item's reference.
    let named = item.image.as_deref().and_then(palantarr_sdk::parse_image_ref).unwrap();
    let img = plugin.image(&cfg, named, ImageSize::Card).await.unwrap().unwrap();
    assert_eq!(img.content_type, "image/jpeg");
    assert_eq!(img.body, vec![0xFF, 0xD8, 0xFF]);

    // Assets listing & streaming
    let assets = plugin.assets(&cfg, "book", "30").await.unwrap();
    assert_eq!(assets.assets.len(), 3);
    let zip = plugin.asset(&cfg, "series:30", None).await.unwrap().bytes().await.unwrap();
    assert_eq!(zip.content_type, "application/zip");
    assert!(zip.bytes.starts_with(b"PK"));
    // Passed on as it comes: a series' archive needn't fit in memory.
    let mut stream = plugin.asset(&cfg, "series:30", None).await.unwrap().stream().await.unwrap();
    assert_eq!(stream.content_type, "application/zip");
    let mut streamed = vec![];
    while let Some(chunk) = stream.chunks.recv().await {
        streamed.extend(chunk.unwrap());
    }
    assert!(streamed.starts_with(b"PK"));
    let meta = plugin.asset(&cfg, "meta:30", None).await.unwrap().bytes().await.unwrap();
    assert_eq!(meta.content_type, "application/json");

    // What's new, for anyone; what's on deck, its account's.
    let deck = plugin.discover_personal(&cfg, json!({})).await.unwrap();
    assert_eq!(deck["lists"][0]["items"][0]["content_rating"]["min_age"], 17);
    for (answer, id) in [(plugin.discover(&cfg, json!({})).await.unwrap(), "recent"), (deck, "recommended")] {
        assert_eq!((answer["lists"].as_array().unwrap().len(), &answer["lists"][0]["id"]), (1, &json!(id)));
        let first = &answer["lists"][0]["items"][0];
        assert_eq!(first["image"], format!("plugin-image:series/{}", first["id"].as_str().unwrap()));
    }

    // progress
    let w_items = palantarr_sdk::testing::progressed(&plugin, &cfg).await;
    assert_eq!(w_items[0]["finished"], true);
    assert_eq!(w_items[0]["last_at"], "2026-10-20T18:00:00Z");
    assert_eq!(w_items[1]["finished"], false);
    assert_eq!(w_items[1]["count"], 1);
    assert_eq!(w_items[2]["count"], 0);
    let begun = plugin.progress(&cfg, json!({ "taken_up": true })).await.unwrap();
    assert_eq!(begun["items"], json!(w_items[..2]), "those read, some or all of them");
    let lists = st.lists.load(Ordering::SeqCst);
    let one = plugin.progress(&cfg, json!({ "items": [w_items[1]["item_id"]] })).await.unwrap();
    assert_eq!(one["items"], json!([w_items[1]]), "the series asked for alone");
    assert_eq!(st.lists.load(Ordering::SeqCst), lists, "every series wasn't read for it");
    let none = plugin.progress(&cfg, json!({ "items": ["99", "not/an/id"] })).await.unwrap();
    assert_eq!(none["items"], json!([]), "one it hasn't, and one no id of its");
    assert!(plugin.progress(&cfg, json!([])).await.is_err(), "an object or nothing");

    // Home stat widget, dataset, and Doctor check
    match plugin.fill(&cfg, "library-count", Default::default()).await.unwrap() {
        FillData::Stat { value, .. } => assert_eq!(value, "3"),
        other => panic!("expected Stat fill, got {other:?}"),
    }
    let ds = plugin.dataset(&cfg, "series").await.unwrap();
    assert_eq!(ds.rows.len(), 3);

    let chk = plugin.check_upstream(&cfg).await;
    assert!(chk.ok, "{}", chk.message);
    assert!(chk.message.contains("3 libraries"));
}

#[tokio::test]
async fn an_asset_is_the_series_its_id_names_and_one_that_isnt_there_is_said() {
    let st = Arc::new(MockKavitaState {
        auth_calls: 0.into(),
        force_first_401: false.into(),
        metadata_down: false.into(),
        lists: 0.into(),
    });
    let url = start_mock_kavita(st).await;
    let cfg = KavitaConfig { url, key: "secret-kavita-key".into(), public_url: None };
    let plugin = Kavita::default();
    let read = async |cfg: &KavitaConfig, id: &str| plugin.asset(cfg, id, None).await?.bytes().await;

    // Every asset listed can be read.
    for listed in plugin.assets(&cfg, "comic", "20").await.unwrap().assets {
        assert!(!read(&cfg, &listed.id).await.unwrap().bytes.is_empty(), "{}", listed.id);
    }
    let cover = read(&cfg, "cover:20").await.unwrap();
    assert_eq!((cover.content_type.as_str(), &cover.bytes[..]), ("image/jpeg", &[0xFF, 0xD8, 0xFF][..]));
    let meta: serde_json::Value = serde_json::from_slice(&read(&cfg, "meta:20").await.unwrap().bytes).unwrap();
    assert_eq!((&meta["series"]["name"], &meta["metadata"]["releaseYear"]), (&json!("Saga"), &json!(1965)));

    // What names nothing Kavita could have is the asker's mistake, and isn't asked for.
    for wrong in ["series:x", "meta:x", "cover:x", "chapter:20", "series"] {
        let refused = read(&cfg, wrong).await.err();
        assert!(matches!(refused, Some(PluginError::BadRequest(_))), "{wrong}: {refused:?}");
    }
    for gone in ["series:99", "meta:99", "cover:99"] {
        assert!(read(&cfg, gone).await.is_err(), "{gone}");
    }
    // A key Kavita refuses.
    let other = KavitaConfig { key: "another".into(), ..cfg };
    let stranger = Kavita::default();
    for id in ["series:20", "meta:20"] {
        assert!(stranger.asset(&other, id, None).await.is_err(), "{id}");
    }
}
