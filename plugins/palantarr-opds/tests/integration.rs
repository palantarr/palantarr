#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use axum::{
    Json, Router,
    extract::Query,
    routing::{get, post},
};
use palantarr_plugin_palantarr_opds::{OPDS_ACQ_CT, OPDS_NAV_CT, OPENSEARCH_CT, Opds};
use palantarr_sdk::{
    FromPlugin, GRANT_HEADER, Item, LibraryFacets, LibraryPage, LibraryRow, USER_HEADER, USER_PERMISSIONS_HEADER, http,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use tokio::net::TcpListener;

use palantarr_sdk::KEY_HEADER;

/// The fields the fake's media types declare as text, which the server's
/// `q` searches.
const TEXT_FIELDS: [&str; 1] = ["author"];

/// Whether `q` (lowercased) is in `item`'s title, subtitle, overview or a
/// declared text field, as the server searches.
fn has(item: &Item, q: &str) -> bool {
    let field = |f: &str| item.fields.get(f).and_then(Value::as_str);
    [Some(item.title.as_str()), item.subtitle.as_deref(), item.overview.as_deref()]
        .into_iter()
        .chain(TEXT_FIELDS.map(field))
        .flatten()
        .any(|s| s.to_lowercase().contains(q))
}

/// `items` as the server pages them: those `q` finds (ignoring case),
/// `limit` from `offset`.
fn paged(items: Vec<FromPlugin<Item>>, params: &HashMap<String, String>) -> Json<LibraryPage> {
    let q = params.get("q").map(|q| q.to_lowercase()).unwrap_or_default();
    let number = |k: &str, or| params.get(k).and_then(|v| v.parse().ok()).unwrap_or(or);
    let (offset, limit) = (number("offset", 0), number("limit", 100));
    let shown: Vec<_> = items.into_iter().filter(|i| has(&i.item, &q)).collect();
    let total = shown.len();
    let rows = shown
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|item| LibraryRow { group: None, progress: None, item })
        .collect();
    Json(LibraryPage {
        fields: vec![],
        rows,
        total,
        offset,
        limit,
        facets: LibraryFacets::default(),
        failures: vec![],
        available_here: false,
    })
}

/// The key the mock server issued: shown on every call to the plugin, as
/// the server shows it.
fn the_key() -> &'static str {
    "opds-key"
}

async fn start_mock_server() -> String {
    let app = Router::new()
        .route("/api/v1/plugins", post(|| async { Json(json!({ "key": "opds-key", "settings_version": 1 })) }))
        .route(
            "/api/v1/settings/plugin",
            get(|| async {
                Json(json!({
                    "version": 1,
                    "values": {
                        "title": "Family Library",
                        "mediaTypes": "book,comic",
                        "pageSize": 10
                    }
                }))
            }),
        )
        .route(
            "/api/v1/library/page",
            get(|Query(params): Query<HashMap<String, String>>| async move {
                let asked = params.get("media_types").map(String::as_str).unwrap_or("");
                let of = |mt: &str| match mt {
                    "book" => vec![FromPlugin {
                        plugin: "books".into(),
                        item: Item {
                            id: "dune-1".into(),
                            media_type: "book".into(),
                            title: "Dune & Messiah".into(),
                            overview: Some("Desert planet epic <classic>".into()),
                            image: Some("https://img.example/dune.jpg".into()),
                            link: Some("https://books.example/dune.epub".into()),
                            fields: BTreeMap::from([("author".into(), json!("Frank Herbert"))]),
                            ..Default::default()
                        },
                    }],
                    "comic" => vec![FromPlugin {
                        plugin: "comics".into(),
                        item: Item {
                            id: "saga-1".into(),
                            media_type: "comic".into(),
                            title: "Saga Vol. 1".into(),
                            link: Some("https://comics.example/saga1.cbz".into()),
                            fields: BTreeMap::from([("author".into(), json!("Brian K. Vaughan"))]),
                            ..Default::default()
                        },
                    }],
                    _ => vec![],
                };
                let items = asked.split(',').flat_map(of).collect();
                paged(items, &params)
            }),
        );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

/// A call to the plugin as a signed-in reader, with the headers the server adds.
fn as_reader(request: http::RequestBuilder) -> http::RequestBuilder {
    request
        .header(KEY_HEADER, the_key())
        .header(USER_HEADER, "alice")
        .header(USER_PERMISSIONS_HEADER, "browse")
        .header(GRANT_HEADER, "g1")
}

/// Gets `url` as a reader: the response.
async fn get_as_reader(client: &http::Client, url: &str) -> http::Response {
    as_reader(client.get(url)).send().await.unwrap()
}

/// Gets the feed at `url` as a reader, which must answer 200: its content
/// type and XML.
async fn feed(client: &http::Client, url: &str) -> (String, String) {
    let resp = get_as_reader(client, url).await;
    assert_eq!(resp.status(), 200);
    let json: Value = resp.json().unwrap();
    (json["content_type"].as_str().unwrap_or_default().to_owned(), json["xml"].as_str().unwrap().to_owned())
}

#[tokio::test]
async fn serves_opds_feeds_search_opensearch_and_enforces_media_type_filter() {
    let server_url = start_mock_server().await;
    let bound = palantarr_sdk::runtime::bind().await.unwrap();
    let base = bound.url.clone();
    let served = bound.serve(Opds, &server_url, None);
    served.host.register().await.unwrap();

    let client = http::Client::new();

    // 1. Root navigation feed
    let (root_ct, root_xml) = feed(&client, &format!("{base}/v1/app/opds.xml")).await;
    assert_eq!(root_ct, OPDS_NAV_CT);
    assert!(root_xml.contains("Family Library"));
    assert!(root_xml.contains("/opds/type/book.xml"));
    assert!(root_xml.contains("/opds/type/comic.xml"));

    // 2. Acquisition feed (all)
    let (all_ct, all_xml) = feed(&client, &format!("{base}/v1/app/opds/all.xml")).await;
    assert_eq!(all_ct, OPDS_ACQ_CT);
    assert!(all_xml.contains("Dune &amp; Messiah"));
    assert!(all_xml.contains("Saga Vol. 1"));
    assert!(all_xml.contains("application/epub+zip"));
    assert!(all_xml.contains("application/vnd.comicbook+zip"));

    // 3. Search feed filters by query (the library's own: titles, overviews
    // and text fields, such as an author)
    for q in ["dune", "frank%20herbert", "desert"] {
        let (_, search_xml) = feed(&client, &format!("{base}/v1/app/opds/search.xml?q={q}")).await;
        assert!(search_xml.contains("Dune &amp; Messiah"), "{q}");
        assert!(!search_xml.contains("Saga Vol. 1"), "{q}");
    }
    let (_, by_author) = feed(&client, &format!("{base}/v1/app/opds/search.xml?q=vaughan")).await;
    assert!(by_author.contains("Saga Vol. 1"));
    assert!(!by_author.contains("Dune &amp; Messiah"));

    // 4. Disallowed media type rejected (422)
    let bad_mt = get_as_reader(&client, &format!("{base}/v1/app/opds/type/movie.xml")).await;
    assert_eq!(bad_mt.status(), 422);

    // 5. OpenSearch description
    let os =
        client.get(format!("{base}/v1/app/opds/opensearch.xml")).header(KEY_HEADER, the_key()).send().await.unwrap();
    assert_eq!(os.status(), 200);
    let os_json: Value = os.json().unwrap();
    assert_eq!(os_json["content_type"], OPENSEARCH_CT);
    assert!(os_json["xml"].as_str().unwrap().contains("searchTerms"));

    // 6. Raw asset endpoint returns raw Atom XML with OPDS Content-Type
    let raw = get_as_reader(&client, &format!("{base}/v1/asset/opds.xml")).await;
    assert_eq!(raw.status(), 200);
    assert_eq!(raw.header("content-type"), Some(OPDS_NAV_CT));
    assert!(raw.text().starts_with("<?xml version=\"1.0\""));

    // 7. Home stat widget
    let stat = get_as_reader(&client, &format!("{base}/v1/fills/opds-catalog")).await;
    assert_eq!(stat.status(), 200);
    let stat_json: Value = stat.json().unwrap();
    assert_eq!(stat_json["value"], "2");

    // 8. Per-type feed returns only books; POST method is rejected (422).
    let (_, books_xml) = feed(&client, &format!("{base}/v1/app/opds/type/book.xml")).await;
    assert!(books_xml.contains("Dune &amp; Messiah"));
    assert!(!books_xml.contains("Saga Vol. 1"));

    let bad_method = as_reader(client.post(format!("{base}/v1/app/opds.xml"))).send().await.unwrap();
    assert_eq!(bad_method.status(), 422);

    served.stop();
}

#[tokio::test]
async fn pagination_and_fallback_bundle_acquisition_link() {
    let app = Router::new()
        .route("/api/v1/plugins", post(|| async { Json(json!({ "key": "opds-key", "settings_version": 1 })) }))
        .route(
            "/api/v1/settings/plugin",
            get(|| async {
                Json(json!({
                    "version": 1,
                    "values": {
                        "title": "Paged Catalog",
                        "mediaTypes": "book",
                        "pageSize": 10
                    }
                }))
            }),
        )
        .route(
            "/api/v1/library/page",
            get(|Query(params): Query<HashMap<String, String>>| async move {
                let items: Vec<FromPlugin<Item>> = (1..=12)
                    .map(|i| FromPlugin {
                        plugin: "books".into(),
                        item: Item {
                            id: format!("book-{i:02}"),
                            media_type: "book".into(),
                            title: format!("Title {i:02}\0"),
                            link: None, // forces fallback bundle acquisition URL
                            ..Default::default()
                        },
                    })
                    .collect();
                paged(items, &params)
            }),
        );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let bound = palantarr_sdk::runtime::bind().await.unwrap();
    let base = bound.url.clone();
    let served = bound.serve(Opds, &format!("http://{addr}"), None);
    served.host.register().await.unwrap();

    let client = http::Client::new();
    let (_, p1_xml) = feed(&client, &format!("{base}/v1/app/opds/all.xml?page=1")).await;
    assert!(p1_xml.contains("rel=\"next\""));
    assert!(!p1_xml.contains("rel=\"previous\""));
    assert!(!p1_xml.contains('\0'));
    assert!(p1_xml.contains("/api/v1/downloads/books/book/book-01/bundle"));
    assert!(!p1_xml.contains("Title 11"));

    let (_, p2_xml) = feed(&client, &format!("{base}/v1/app/opds/all.xml?page=2")).await;
    assert!(p2_xml.contains("rel=\"previous\""));
    assert!(!p2_xml.contains("rel=\"next\""));
    assert!(p2_xml.contains("Title 12"));

    served.stop();
}
