#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use axum::{Router, http::StatusCode, response::Html, routing::get};
use palantarr_plugin_palantarr_http_directory::{Config, DirectorySource, HttpDirectory, parse_autoindex};
use palantarr_sdk::{ArtworkResolveRequest, IndexerSearchRequest, LibraryQuery, protocol, runtime::Plugin};
use serde_json::json;
use tokio::net::TcpListener;

async fn start_mock_tree() -> String {
    let app = Router::new()
        .route(
            "/tree/",
            get(|| async {
                Html(
                    r#"<html><body><pre>
<a href="../">Parent Directory</a>
<a href="sub/">sub/</a>             2026-11-01 10:00  -
<a href="broken/">broken/</a>       2026-11-01 10:00  -
<a href="very-long-archive-filename-2026.tar.xz">very-long-archive-fi..&gt;</a> 2026-11-01 10:00 12M
</pre></body></html>"#,
                )
            }),
        )
        .route(
            "/tree/sub/",
            get(|| async {
                // Cyclic link back to /tree/ plus a real nested file.
                Html(
                    r#"<html><body><pre>
<a href="/tree/">Back to root</a>
<a href="loop/">loop/</a>
<a href="nested-readme.txt">nested-readme.txt</a>  2026-11-02 09:00  512
</pre></body></html>"#,
                )
            }),
        )
        .route("/tree/sub/loop/", get(|| async { Html(r#"<html><body><a href="/tree/sub/">up</a></body></html>"#) }))
        .route("/tree/broken/", get(|| async { StatusCode::FORBIDDEN }));

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn respects_max_depth_skips_broken_subdirs_avoids_cycles_and_recovers_truncated_names() {
    let base = start_mock_tree().await;
    let plugin = HttpDirectory::default();

    // max_depth = 0 stays on root only (1 file, ignores sub/ and broken/).
    let depth0 = Config {
        sources: vec![DirectorySource {
            name: "Tree".into(),
            url: format!("{base}/tree/"),
            media_type: "file".into(),
            label: None,
            library: true,
            max_depth: 0,
            include: None,
            cover: None,
        }],
        ..Config::default()
    };
    let root_only = plugin.library_with(&depth0, LibraryQuery::default()).await.unwrap();
    assert_eq!(root_only.len(), 1);
    assert_eq!(root_only[0].title, "very-long-archive-filename-2026.tar.xz");
    assert_eq!(root_only[0].fields["extension"], json!("xz"));

    // max_depth = 3 recurses into sub/, survives 403 on broken/, and terminates on loop/.
    let deep = Config {
        sources: vec![DirectorySource {
            name: "Tree".into(),
            url: format!("{base}/tree/"),
            media_type: "file".into(),
            label: None,
            library: true,
            max_depth: 3,
            include: None,
            cover: None,
        }],
        ..Config::default()
    };
    let all = plugin.library_with(&deep, LibraryQuery::default()).await.unwrap();
    assert_eq!(all.len(), 2);
    assert!(all.iter().any(|i| i.title == "nested-readme.txt"));

    // Media type filter excludes non-matching sources.
    let filtered = plugin.library_with(&deep, LibraryQuery::of("movie")).await.unwrap();
    assert!(filtered.is_empty());
}

#[tokio::test]
async fn test_setting_validates_live_sources_and_rejects_bad_urls() {
    let base = start_mock_tree().await;
    let plugin = HttpDirectory::default();

    let ok = plugin.test_setting("sources", json!({ "name": "Good", "url": format!("{base}/tree/") })).await.unwrap();
    assert!(ok.ok, "expected ok: {}", ok.message);
    assert!(ok.message.contains("3 entries"));
    // Its scheme in any case.
    let upper = format!("{}/tree/", base.replacen("http://", "HTTP://", 1));
    let ok = plugin.test_setting("sources", json!({ "name": "Upper", "url": upper })).await.unwrap();
    assert!(ok.ok && ok.message.contains("3 entries"), "expected ok: {}", ok.message);

    let fail = plugin
        .test_setting("sources", json!({ "name": "Missing", "url": format!("{base}/tree/broken/") }))
        .await
        .unwrap();
    assert!(!fail.ok);

    let err = plugin
        .test_setting("sources", json!({ "name": "BadScheme", "url": "ftp://example.org/files/" }))
        .await
        .unwrap_err();
    assert!(format!("{err}").contains("http://"));

    // Direct parser test for truncated Apache text recovery.
    let parsed = parse_autoindex(
        "https://mirror.example/files/",
        r#"<a href="My%20Very%20Long%20Book.epub">My Very Long B..&gt;</a> 2026-11-01 12:00 2.0M"#,
    );
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].name, "My Very Long Book.epub");
    assert_eq!(parsed[0].size_bytes, Some(2 * 1024 * 1024));
}

#[tokio::test]
async fn one_source_failing_never_hides_the_others() {
    let base = start_mock_tree().await;
    let plugin = HttpDirectory::default();
    let source = |name: &str, path: &str| DirectorySource {
        name: name.into(),
        url: format!("{base}{path}"),
        media_type: "file".into(),
        label: None,
        library: true,
        max_depth: 0,
        include: None,
        cover: None,
    };
    let cfg = Config { sources: vec![source("Gone", "/missing/"), source("Tree", "/tree/")], ..Config::default() };
    let items = plugin.library_with(&cfg, LibraryQuery::default()).await.expect("the other source's files");
    assert!(!items.is_empty());
    let found =
        plugin.search_with(&cfg, palantarr_sdk::SearchQuery::new("archive")).await.expect("the other source's matches");
    assert_eq!(found.len(), 1);
    // Every source failing is a failure, not nothing found.
    let all_gone = Config { sources: vec![source("Gone", "/missing/")], ..Config::default() };
    assert!(plugin.library_with(&all_gone, LibraryQuery::default()).await.is_err());
}

#[tokio::test]
async fn browsing_then_requesting_crawls_a_source_once() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let fetches = Arc::new(AtomicUsize::new(0));
    let counted = fetches.clone();
    let app = Router::new().route(
        "/files/",
        get(move || {
            counted.fetch_add(1, Ordering::SeqCst);
            async { Html(r#"<pre><a href="notes.txt">notes.txt</a>  2026-11-01 10:00  512</pre>"#) }
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let cfg = Config {
        sources: vec![DirectorySource {
            name: "Files".into(),
            url: format!("{base}/files/"),
            media_type: "file".into(),
            label: None,
            library: true,
            max_depth: 0,
            include: None,
            cover: None,
        }],
        ..Config::default()
    };
    let plugin = HttpDirectory::default();
    let listed = plugin.library_with(&cfg, LibraryQuery::default()).await.unwrap();
    assert_eq!(listed.len(), 1);
    let found = plugin.lookup_with(&cfg, "file", &listed[0].id).await.unwrap();
    assert!(found.is_some());
    // The lookup a request makes reads the listing just crawled.
    assert_eq!(fetches.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_request_says_what_the_downloader_said() {
    use axum::{Json, response::IntoResponse, routing::post};
    use palantarr_sdk::{ItemRef, RequestStatus, runtime::Host};

    let files = Router::new()
        .route("/files/", get(|| async { Html(r#"<pre><a href="a.iso">a.iso</a> 2026-11-01 10:00 1M</pre>"#) }));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, files).await.unwrap() });
    let cfg = Config {
        sources: vec![DirectorySource {
            name: "Files".into(),
            url: format!("{base}/files/"),
            media_type: "file".into(),
            label: None,
            library: true,
            max_depth: 0,
            include: None,
            cover: None,
        }],
        ..Config::default()
    };
    let plugin = HttpDirectory::default();
    let id = plugin.library_with(&cfg, LibraryQuery::default()).await.unwrap()[0].id.clone();

    let cases = [
        (
            Some(json!({ "answers": [{ "plugin": "dl", "payload": { "id": "j1" } }], "failures": [] })),
            RequestStatus::Requested,
            "j1",
        ),
        (
            Some(json!({ "answers": [], "failures": [{ "plugin": "dl", "error": "disk full" }] })),
            RequestStatus::Failed,
            "dl: disk full",
        ),
        (None, RequestStatus::Failed, "broker down"),
        // Nothing downloads over HTTP: the link is the answer.
        (Some(json!({ "answers": [], "failures": [] })), RequestStatus::Available, "a.iso"),
    ];
    for (answer, status, says) in cases {
        let app = Router::new().route(
            "/api/v1/broker/call",
            post(move || {
                let answer = answer.clone();
                async move {
                    match answer {
                        Some(a) => Json(a).into_response(),
                        None => (StatusCode::INTERNAL_SERVER_ERROR, "broker down").into_response(),
                    }
                }
            }),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let host = Host::new(&server, "http://127.0.0.1:9", None);
        let out = plugin.request_on(Some(&host), &cfg, ItemRef::new("file", &id)).await.unwrap();
        assert_eq!(out.status, status, "{out:?}");
        assert!(out.message.as_deref().unwrap_or_default().contains(says), "{out:?}");
    }
}

#[tokio::test]
async fn answers_indexer_search_with_releases_and_its_feed_newest_first() {
    let base = start_mock_tree().await;
    let plugin = HttpDirectory::default();
    let cfg = Config {
        sources: vec![DirectorySource {
            name: "Tree".into(),
            url: format!("{base}/tree/"),
            media_type: "file".into(),
            label: None,
            library: true,
            max_depth: 3,
            include: None,
            cover: None,
        }],
        ..Config::default()
    };

    let found = plugin
        .indexer_search_with(&cfg, &IndexerSearchRequest { query: "archive 2026".into(), ..Default::default() })
        .await
        .unwrap();
    assert_eq!(found.results.len(), 1);
    let r = &found.results[0];
    assert_eq!(r.title, "very-long-archive-filename-2026.tar.xz");
    assert_eq!(r.indexer, "Tree");
    assert_eq!(r.protocol_tag(), Some(protocol::HTTP));
    assert_eq!(r.download_url.as_deref(), Some(format!("{base}/tree/very-long-archive-filename-2026.tar.xz").as_str()));
    assert_eq!(r.size_bytes, 12 * 1024 * 1024);
    assert_eq!(r.publish_date.as_deref(), Some("2026-11-01T10:00:00Z"));

    // No query: the feed, newest first.
    let feed = plugin.indexer_search_with(&cfg, &IndexerSearchRequest::default()).await.unwrap();
    let titles: Vec<&str> = feed.results.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(titles, ["nested-readme.txt", "very-long-archive-filename-2026.tar.xz"]);

    // Another media type, another protocol, or past the limit: nothing.
    for req in [
        IndexerSearchRequest { media_type: Some("movie".into()), ..Default::default() },
        IndexerSearchRequest { protocol: Some(protocol::NZB.into()), ..Default::default() },
        IndexerSearchRequest { offset: Some(2), ..Default::default() },
    ] {
        assert!(plugin.indexer_search_with(&cfg, &req).await.unwrap().results.is_empty(), "{req:?}");
    }
    let one =
        plugin.indexer_search_with(&cfg, &IndexerSearchRequest { limit: Some(1), ..Default::default() }).await.unwrap();
    assert_eq!(one.results.len(), 1);
}

#[tokio::test]
async fn a_source_kept_out_of_the_library_only_answers_indexer_searches() {
    let base = start_mock_tree().await;
    let plugin = HttpDirectory::default();
    let source = |name: &str, media_type: &str, library: bool| DirectorySource {
        name: name.into(),
        url: format!("{base}/tree/"),
        media_type: media_type.into(),
        label: None,
        library,
        max_depth: 0,
        include: None,
        cover: None,
    };
    let cfg =
        Config { sources: vec![source("Files", "file", true), source("Games", "game", false)], ..Config::default() };

    // Its releases, for its media type.
    let asked = IndexerSearchRequest { query: "archive".into(), media_type: Some("game".into()), ..Default::default() };
    let found = plugin.indexer_search_with(&cfg, &asked).await.unwrap();
    assert_eq!(found.results.iter().map(|r| r.indexer.as_str()).collect::<Vec<_>>(), ["Games"]);

    // Never its files as items: in no library, search or lookup.
    for q in [LibraryQuery::default(), LibraryQuery::of("game")] {
        let items = plugin.library_with(&cfg, q).await.unwrap();
        assert!(items.iter().all(|i| i.media_type == "file"), "{items:?}");
    }
    let hits = plugin.search_with(&cfg, palantarr_sdk::SearchQuery::new("archive")).await.unwrap();
    assert_eq!(hits.iter().map(|h| h.item.media_type.as_str()).collect::<Vec<_>>(), ["file"]);
    let id = "games:very-long-archive-filename-2026.tar.xz";
    assert!(plugin.lookup_with(&cfg, "game", id).await.unwrap().is_none());
}

#[tokio::test]
async fn a_source_with_an_include_pattern_lists_only_the_files_it_matches() {
    let base = start_mock_tree().await;
    let plugin = HttpDirectory::default();
    let source = DirectorySource::from_value(&json!({
        "name": "Tree",
        "url": format!("{base}/tree/"),
        "max_depth": 3,
        "include": "NESTED-*.txt",
    }))
    .unwrap();
    assert_eq!(source.include.as_deref(), Some("NESTED-*.txt"));
    let cfg = Config { sources: vec![source], ..Config::default() };
    let items = plugin.library_with(&cfg, LibraryQuery::default()).await.unwrap();
    let titles: Vec<_> = items.iter().map(|i| i.title.as_str()).collect();
    assert_eq!(titles, ["nested-readme.txt"], "a pattern matches a file's whole name, in any case");

    let none = DirectorySource::from_value(&json!({ "name": "Tree", "url": "https://example.org/", "include": "  " }));
    assert_eq!(none.unwrap().include, None, "a blank pattern is no pattern");
}

/// A site whose files have pictures listed beside them.
async fn start_pictured() -> String {
    let png = |name: &'static str| get(move || async move { ([("content-type", "image/png")], name) });
    let listing = r#"<pre>
<a href="First%20Song.mp3">First Song.mp3</a> 2026-11-01 10:00 1M
<a href="Second.mp3">Second.mp3</a> 2026-11-01 10:00 1M
<a href="first%20song.PNG">first song.PNG</a> 2026-11-01 10:00 1K
<a href="Folder.png">Folder.png</a> 2026-11-01 10:00 1K
<a href="bare/">bare/</a> 2026-11-01 10:00 -
</pre>"#;
    let app = Router::new()
        .route("/music/", get(move || async move { Html(listing) }))
        .route("/music/bare/", get(|| async { Html(r#"<a href="Third.mp3">Third.mp3</a>"#) }))
        .route("/music/first%20song.PNG", png("own"))
        .route("/music/Folder.png", png("folder"))
        .route("/art/front.png", png("given"));
    palantarr_sdk::testing::serve(app).await
}

/// What each file `source` lists shows as its cover, by its title: none, the bytes streamed for it.
async fn covers(source: serde_json::Value) -> Vec<(String, Option<String>)> {
    let cfg = Config { sources: vec![DirectorySource::from_value(&source).unwrap()], ..Config::default() };
    let plugin = HttpDirectory::default();
    let mut out = vec![];
    for item in plugin.library_with(&cfg, LibraryQuery::default()).await.unwrap() {
        let bytes = match item.image.as_deref() {
            None => None,
            Some(image) => {
                let reference = palantarr_sdk::parse_image_ref(image).expect("streamed by the plugin");
                let image = plugin.image_with(&cfg, reference).await.unwrap().expect("an image");
                assert_eq!(image.content_type, "image/png");
                Some(String::from_utf8(image.body.to_vec()).unwrap())
            }
        };
        out.push((item.title, bytes));
    }
    out
}

#[tokio::test]
async fn a_files_cover_is_the_picture_listed_beside_it_or_the_one_its_source_gives() {
    let base = start_pictured().await;
    let source = json!({ "name": "Music", "url": format!("{base}/music/"), "media_type": "music", "include": "*.mp3" });
    let with = |cover: &str| {
        let mut source = source.clone();
        source["cover"] = json!(cover);
        source
    };
    let shown = |own: Option<&str>, folder: Option<&str>, bare: Option<&str>| {
        [("First Song.mp3", own), ("Second.mp3", folder), ("Third.mp3", bare)]
            .map(|(title, bytes)| (title.to_owned(), bytes.map(str::to_owned)))
    };
    assert_eq!(
        covers(source.clone()).await,
        shown(Some("own"), Some("folder"), None),
        "its own name, then its folder's"
    );
    for given in ["../art/front.png", "/art/front.png", &format!("{base}/art/front.png")] {
        assert_eq!(covers(with(given)).await, shown(Some("given"), Some("given"), Some("given")), "{given}");
    }
}

#[tokio::test]
async fn an_image_is_only_a_listed_files_cover() {
    let base = start_pictured().await;
    let source = json!({ "name": "Music", "url": format!("{base}/music/"), "media_type": "music", "include": "*.mp3" });
    let cfg = Config { sources: vec![DirectorySource::from_value(&source).unwrap()], ..Config::default() };
    let plugin = HttpDirectory::default();
    for not in ["cover/music/music:Folder.png", "cover/music/music:bare/Third.mp3", "cover/book/music:Second.mp3", "x"]
    {
        assert!(plugin.image_with(&cfg, not).await.unwrap().is_none(), "{not}");
    }
}

/// A file is looked up by its address too, of a source in the library or
/// not, and named by the id its release is.
#[tokio::test]
async fn a_file_is_looked_up_by_its_address() {
    let base = start_pictured().await;
    let source = json!({
        "name": "Music", "url": format!("{base}/music/"), "media_type": "music", "include": "*.mp3", "library": false,
    });
    let cfg = Config { sources: vec![DirectorySource::from_value(&source).unwrap()], ..Config::default() };
    let plugin = HttpDirectory::default();
    let found = plugin.indexer_search_with(&cfg, &IndexerSearchRequest::default()).await.unwrap().results;
    let release = found.iter().find(|r| r.title == "Second.mp3").unwrap();
    let url = release.download_url.as_deref().unwrap();
    let item = plugin.item_with(&cfg, "music", url).await.unwrap().unwrap();
    assert_eq!((item.title.as_str(), item.link.as_deref()), ("Second.mp3", Some(url)));
    assert!(!item.external_ids.is_empty());
    assert_eq!(item.external_ids, release.external_ids);
    assert!(plugin.item_with(&cfg, "book", url).await.unwrap().is_none());
    assert!(plugin.item_with(&cfg, "music", &format!("{base}/music/none.mp3")).await.unwrap().is_none());
    // By its id, only a source's in the library.
    assert!(plugin.item_with(&cfg, "music", &item.id).await.unwrap().is_none());
}

/// A manager fetching a file asks for its art by the id its release names:
/// of a source in the library or not.
#[tokio::test]
async fn a_release_names_its_cover_for_the_manager_that_fetches_it() {
    let base = start_pictured().await;
    let source = json!({
        "name": "Music", "url": format!("{base}/music/"), "media_type": "music", "include": "*.mp3", "library": false,
    });
    let cfg = Config { sources: vec![DirectorySource::from_value(&source).unwrap()], ..Config::default() };
    let plugin = HttpDirectory::default();
    let found = plugin.indexer_search_with(&cfg, &IndexerSearchRequest::default()).await.unwrap().results;
    let mut streamed = vec![];
    for release in &found {
        let lookup = palantarr_sdk::ArtworkLookup {
            media_type: "music".into(),
            external_ids: release.external_ids.clone(),
            roles: vec![palantarr_sdk::ArtworkRole::Cover],
            ..Default::default()
        };
        let covers = palantarr_plugin_palantarr_http_directory::artwork(&ArtworkResolveRequest { items: vec![lookup] });
        let Some(cover) = covers[0].roles.get(&palantarr_sdk::ArtworkRole::Cover) else { continue };
        let image = plugin.image_with(&cfg, palantarr_sdk::parse_image_ref(cover).unwrap()).await.unwrap().unwrap();
        streamed.push((release.title.as_str(), String::from_utf8(image.body.to_vec()).unwrap()));
    }
    streamed.sort_unstable();
    assert_eq!(streamed, [("First Song.mp3", "own".to_owned()), ("Second.mp3", "folder".to_owned())]);
    assert_eq!(found.len(), 3, "the one with no cover is offered too");
}
