use axum::{
    Router,
    http::{StatusCode, header},
    routing::get,
};
use palantarr_plugin_palantarr_nfo::{SidecarConfig, SidecarMetadata};
use palantarr_sdk::testing::TempDir;
use serde_json::json;
use tokio::net::TcpListener;

#[tokio::test]
async fn writes_nfo_and_artwork_sidecars_with_traversal_overwrite_and_validation_guards() {
    let tmp = TempDir::new("sidecar-test");
    let root = tmp.path().to_owned();

    let app = Router::new()
        .route(
            "/poster.png",
            get(|| async { (StatusCode::OK, [(header::CONTENT_TYPE, "image/png")], vec![0x89, b'P', b'N', b'G']) }),
        )
        .route("/huge.jpg", get(|| async { (StatusCode::OK, [(header::CONTENT_TYPE, "image/jpeg")], vec![0u8; 4096]) }))
        .route(
            "/bad.html",
            get(|| async { (StatusCode::OK, [(header::CONTENT_TYPE, "text/html")], "<html>nope</html>") }),
        );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let cfg =
        SidecarConfig { media_root: root.to_string_lossy().into_owned(), overwrite: false, max_artwork_bytes: 2048 };
    let plugin = SidecarMetadata::default();

    // 1. Storage Doctor check passes on writable dir, fails on non-existent dir.
    let chk = plugin.check_storage_with(&cfg).await;
    assert!(chk.ok, "{}", chk.message);
    let bad_cfg = SidecarConfig { media_root: root.join("missing").to_string_lossy().into_owned(), ..cfg.clone() };
    assert!(!plugin.check_storage_with(&bad_cfg).await.ok);

    // 2. One call writes a title's sidecars: movie.nfo, and its artwork
    // (cover -> poster.png).
    let res = plugin
        .handle_capability_with(
            &cfg,
            "sidecar.write",
            json!({
                "dir": "Movies/Arrival (2016)",
                "kind": "movie",
                "title": "Arrival & Beyond",
                "year": 2016,
                "genres": ["Sci-Fi"],
                "external_ids": { "imdb": "tt2543164" },
                "artwork": [{ "role": "cover", "url": format!("http://{addr}/poster.png") }]
            }),
        )
        .await
        .unwrap();
    let written: Vec<_> =
        res["files"].as_array().unwrap().iter().map(|f| (f["filename"].clone(), f["bytes"].clone())).collect();
    assert_eq!(written[0].0, "movie.nfo");
    assert_eq!(written[1], (json!("poster.png"), json!(4)));
    assert!(root.join("Movies").join("Arrival (2016)").join("poster.png").is_file());
    let nfo_path = root.join("Movies").join("Arrival (2016)").join("movie.nfo");
    let content = std::fs::read_to_string(&nfo_path).unwrap();
    assert!(content.contains("<title>Arrival &amp; Beyond</title>"));
    assert!(content.contains("<uniqueid type=\"imdb\" default=\"true\">tt2543164</uniqueid>"));

    // 3. Re-writing with overwrite=false fails; overwrite=true succeeds.
    assert!(
        plugin
            .handle_capability_with(
                &cfg,
                "sidecar.write",
                json!({ "dir": "Movies/Arrival (2016)", "kind": "movie", "title": "Arrival v2" })
            )
            .await
            .is_err()
    );
    let ov = plugin
        .handle_capability_with(
            &cfg,
            "sidecar.write",
            json!({
                "dir": "Movies/Arrival (2016)",
                "kind": "movie",
                "title": "Arrival v2",
                "overwrite": true
            }),
        )
        .await
        .unwrap();
    assert_eq!(ov["files"][0]["filename"], "movie.nfo");
    assert!(std::fs::read_to_string(&nfo_path).unwrap().contains("Arrival v2"));

    // 4. Path traversal is strictly refused.
    assert!(
        plugin
            .handle_capability_with(&cfg, "sidecar.write", json!({ "dir": "../outside", "title": "Escape" }))
            .await
            .is_err()
    );

    // 5. Artwork alone; one not an image, or too big, is refused.

    assert!(
        plugin
            .handle_capability_with(
                &cfg,
                "sidecar.write",
                json!({ "dir": "Movies/Arrival (2016)", "artwork": [{ "role": "poster", "url": format!("http://{addr}/bad.html") }] })
            )
            .await
            .is_err()
    );
    assert!(
        plugin
            .handle_capability_with(
                &cfg,
                "sidecar.write",
                json!({ "dir": "Movies/Arrival (2016)", "artwork": [{ "role": "backdrop", "url": format!("http://{addr}/huge.jpg") }] })
            )
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_media_available_event_writes_the_items_sidecars() {
    use palantarr_sdk::{
        Artwork, EmitEvent,
        events::{ArrivedFile, MEDIA_AVAILABLE, MediaAvailable},
    };

    let app = Router::new().route(
        "/cover.png",
        get(|| async { (StatusCode::OK, [(header::CONTENT_TYPE, "image/png")], vec![0x89, b'P', b'N', b'G']) }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let tmp = TempDir::new("sidecar-event");
    let root = tmp.path().to_owned();
    let cfg =
        SidecarConfig { media_root: root.to_string_lossy().into_owned(), overwrite: false, max_artwork_bytes: 2048 };
    // As a manager sends it: the title, its artwork, and a file with a
    // title of its own.
    let sent = EmitEvent::of(
        MEDIA_AVAILABLE,
        "series",
        "7",
        &MediaAvailable {
            title: "Severance".into(),
            dir: Some("Series/Severance".into()),
            files: vec![ArrivedFile {
                path: "Series/Severance/Season 01/Severance - S01E01.mkv".into(),
                title: Some("Good News About Hell".into()),
                kind: Some("episode".into()),
            }],
            year: Some(2022),
            artwork: vec![Artwork { role: "cover".into(), url: format!("http://{addr}/cover.png") }],
            ..Default::default()
        },
    );
    let heard = sent.stamped("1".into(), "a-manager");

    SidecarMetadata::default().on_event_with(&cfg, &heard).await.unwrap();
    let show = root.join("Series/Severance");
    let nfo = std::fs::read_to_string(show.join("tvshow.nfo")).unwrap();
    assert!(nfo.contains("<title>Severance</title>") && nfo.contains("<year>2022</year>"), "{nfo}");
    assert!(show.join("poster.png").is_file());
    let episode = std::fs::read_to_string(show.join("Season 01/Severance - S01E01.nfo")).unwrap();
    assert!(
        episode.contains("<episodedetails>") && episode.contains("<title>Good News About Hell</title>"),
        "{episode}"
    );
}

#[tokio::test]
async fn a_title_of_a_kind_without_a_file_name_of_its_own_names_its_nfo() {
    let tmp = TempDir::new("sidecar-names");
    let cfg = SidecarConfig {
        media_root: tmp.path().to_string_lossy().into_owned(),
        overwrite: false,
        max_artwork_bytes: 2048,
    };
    let plugin = SidecarMetadata::default();
    for (kind, title, named) in [
        ("book", "Dune: Messiah?", "Dune Messiah.nfo"),
        ("episode", "Good News About Hell", "Good News About Hell.nfo"),
        // Nothing left of it to name a file by.
        ("something", "...", "metadata.nfo"),
    ] {
        let asked = json!({ "dir": "Shelf", "kind": kind, "title": title });
        let res = plugin.handle_capability_with(&cfg, "sidecar.write", asked).await.unwrap();
        assert_eq!(res["files"][0]["filename"], named, "{kind} {title}");
        assert!(tmp.path().join("Shelf").join(named).is_file(), "{named}");
    }
}
