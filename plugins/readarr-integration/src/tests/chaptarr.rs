use super::*;
use palantarr_arr_client::integration::Managed;
use palantarr_sdk::sync::Locked as _;

fn library_ebook() -> Value {
    json!({
        "id": 42, "foreignBookId": "hc:1001", "title": "The Left Hand of Darkness", "titleSlug": "left-hand",
        "overview": "Winter.", "releaseDate": "1969-03-01T00:00:00Z", "mediaType": "ebook",
        "author": {"authorName": "Ursula K. Le Guin", "foreignAuthorId": "hc:77", "path": "/books/ebooks/Le Guin"},
        "seriesTitle": "Hainish Cycle", "genres": ["Science Fiction"], "ratings": {"votes": 9, "value": 4.18},
        "images": [{"coverType": "cover", "url": "/MediaCover/Books/42/cover.jpg?lastWrite=1", "remoteUrl": "https://img/lhd.jpg"}],
        "pageCount": 304, "hasFiles": false, "statistics": {"bookFileCount": 1, "sizeOnDisk": 100}
    })
}

#[test]
fn a_library_ebook_maps_to_a_book_with_its_fields() {
    let b = book(library_ebook());
    assert_eq!(b.format_in(&BOTH), Some(Format::Ebook));
    let i = item(&b, Format::Ebook, &[], Some("https://chaptarr.example")).unwrap();
    assert_eq!((i.id.as_str(), i.media_type.as_str()), ("hc:1001|hc:77", "book"));
    assert!(i.available);
    assert_eq!(i.subtitle.as_deref(), Some("Ursula K. Le Guin · 1969"));
    assert_eq!(i.image.as_deref(), Some("plugin-image:Books/42/cover.jpg"), "Readarr's own copy");
    assert_eq!(i.link.as_deref(), Some("https://chaptarr.example/book/left-hand"));
    assert_eq!(i.fields["author"], serde_json::json!(["Ursula K. Le Guin"]));
    assert_eq!(i.fields["rating"], 4.2);
    assert_eq!(i.fields["pages"], 304);
    assert_eq!(i.fields["collection"], serde_json::json!(["Hainish Cycle"]));
    assert_eq!(i.fields["genre"], serde_json::json!(["Science Fiction"]));
    let declared: Vec<String> = fields(Format::Ebook).into_iter().map(|f| f.id).collect();
    assert!(i.fields.keys().all(|k| declared.contains(k)));
    assert_eq!(b.status(), RequestStatus::Available);
}

#[test]
fn an_audiobook_has_its_narrator_and_length() {
    let mut v = library_ebook();
    v["mediaType"] = json!("audiobook");
    v["narrator"] = json!("Ann One, Bo Two");
    v["seriesTitle"] = json!("Lanterns #2; Roads");
    v["durationMinutes"] = json!(540);
    v["statistics"] = json!({"bookFileCount": 0});
    let b = book(v);
    assert_eq!(b.format_in(&BOTH), Some(Format::Audiobook));
    let i = item(&b, Format::Audiobook, &[], None).unwrap();
    assert_eq!(i.media_type, "audiobook");
    assert_eq!((&i.fields["narrator"], i.fields["runtime"].as_i64()), (&json!(["Ann One", "Bo Two"]), Some(540)));
    assert_eq!(i.fields["collection"], json!(["Lanterns", "Roads"]), "each series, without its place in it");
    let declared = fields(Format::Audiobook);
    assert!(
        [palantarr_sdk::Field::narrator(), palantarr_sdk::Field::collection()].iter().all(|f| declared.contains(f))
    );
    assert!(!i.fields.contains_key("pages"));
    assert!(!i.available);
    assert_eq!(b.status(), RequestStatus::Approved);
}

#[test]
fn a_lookup_result_without_a_work_id_is_left_out() {
    let found = book(json!({"title": "Nothing", "foreignBookId": ""}));
    assert!(item(&found, Format::Ebook, &[], None).is_none());
    let remote = book(json!({"title": "New", "foreignBookId": "gr:5", "author": {"foreignAuthorId": "gr:9"}}));
    assert!(!remote.in_library());
    assert_eq!(remote.status(), RequestStatus::Requested);
    assert_eq!(remote.format_in(&BOTH), None);
    assert!(item(&remote, Format::Audiobook, &[], Some("https://c")).unwrap().link.is_none());
}

#[test]
fn releases_in_range_become_entries_by_format() {
    let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day).unwrap();
    let mut v = library_ebook();
    v["releaseDate"] = json!("2026-12-08T00:00:00Z");
    let e = entry(&book(v.clone()), &BOTH, d(2026, 12, 1), d(2026, 12, 31), None).unwrap();
    assert_eq!((e.media_type.as_str(), e.label.as_str()), ("book", "Published"));
    assert_eq!(e.subtitle.as_deref(), Some("Ursula K. Le Guin"));
    v["mediaType"] = json!("audiobook");
    let a = entry(&book(v.clone()), &BOTH, d(2026, 12, 1), d(2026, 12, 31), None).unwrap();
    assert_eq!(a.label, "Audiobook release");
    assert!(entry(&book(v), &BOTH, d(2027, 1, 1), d(2027, 1, 31), None).is_none());
}

#[test]
fn requests_name_a_format_and_both_ids() {
    let r = |t: &str, id: &str| ItemRef::new(t, id);
    let (f, b, a) = parse_ref(&r("audiobook", "hc:1001|hc:77"), &BOTH).unwrap();
    assert_eq!((f, b.as_str(), a.as_str()), (Format::Audiobook, "hc:1001", "hc:77"));
    assert!(parse_ref(&r("movie", "hc:1|hc:2"), &BOTH).is_err());
    assert!(parse_ref(&r("book", "hc:1001"), &BOTH).is_err());
    assert!(parse_ref(&r("book", "hc:1001|"), &BOTH).is_err());
    assert_eq!(Format::Ebook.setting("QualityProfile"), "ebookQualityProfile");
}

/// A Chaptarr that takes `book/import` as Chaptarr 0.9 does: it refuses
/// (400) an `authorMonitoring.monitorExisting` that isn't a string. It
/// has nothing yet, one profile and folder each; `imported` gets the body.
async fn chaptarr_importing(imported: Arc<std::sync::Mutex<Value>>) -> String {
    let up = Upstream::start(move |asked| {
        if asked.is("POST", "/api/v1/book/import") {
            let sent = asked.json();
            let refused = sent["authorMonitoring"].get("monitorExisting").is_some_and(|v| !v.is_string());
            *imported.locked() = sent;
            if refused {
                Answer::json(json!({ "errors": { "$.authorMonitoring.monitorExisting": ["not a string"] } }))
                    .with_status(400)
            } else {
                Answer::json(json!({ "id": 1 }))
            }
        } else if asked.is("GET", "/api/v1/book") {
            Answer::json(json!([]))
        } else if asked.is("GET", "/api/v1/rootfolder") {
            Answer::json(json!([{ "id": 3, "name": "ebook", "path": "/books/ebooks" }]))
        } else if asked.is("GET", "/api/v1/") {
            Answer::json(json!([{ "id": 2, "name": "E-Book" }]))
        } else {
            Answer::json(json!({})).with_status(404)
        }
    })
    .await;
    up.url().to_owned()
}

#[tokio::test]
async fn a_request_imports_the_book_in_its_format_only() {
    let imported = Arc::new(std::sync::Mutex::new(Value::Null));
    let c = chaptarr(&chaptarr_importing(imported.clone()).await);
    let got = Managed(Readarr::default()).request(&c, ItemRef::new(BOOK, "gr:3165724|gr:6988")).await.unwrap();
    assert_eq!(got.status, RequestStatus::Approved);
    assert_eq!(
        *imported.lock().unwrap(),
        json!({
            "foreignBookId": "gr:3165724", "foreignAuthorId": "gr:6988", "mediaType": "ebook",
            "rootFolder": "/books/ebooks", "qualityProfileId": 2, "metadataProfileId": 2,
            "authorMonitoring": {
                "monitor": "none", "monitorFuture": false, "ebookMonitored": true,
                "audiobookMonitored": false, "searchForMissing": true
            }
        })
    );
}

#[test]
fn its_manifest_is_valid() {
    let m = manifest_for(Flavour::Chaptarr, &BOTH);
    palantarr_sdk::testing::requires(&m, &["url", "apiKey"]);
    assert_eq!(m.name, "Chaptarr");
    assert_eq!(formats(Some("audiobook"), &BOTH), [Format::Audiobook]);
    assert!(formats(Some("movie"), &BOTH).is_empty());
}

#[tokio::test]
async fn it_has_no_other_check() {
    assert!(matches!(Readarr::default().check("nope").await, Err(PluginError::BadRequest(_))));
}

#[tokio::test]
async fn health_check_and_books_dataset_work() {
    let up = Upstream::start(|asked| {
        if asked.is("GET", "/api/v1/health") {
            Answer::text("application/json", "[]")
        } else {
            Answer::json(json!([library_ebook()]))
        }
    })
    .await;
    let plugin = Managed(Readarr::default());
    let cfg = chaptarr(up.url());
    assert!(plugin.client(&cfg).check_health().await.ok);
    let ds = plugin.dataset(&cfg, "books").await.unwrap();
    assert_eq!(ds.rows.len(), 1);
    assert_eq!(ds.rows[0]["format"], "ebook");
    assert_eq!(ds.rows[0]["author"], json!(["Ursula K. Le Guin"]));
    assert!(matches!(plugin.dataset(&cfg, "other").await, Err(PluginError::Unsupported)));
}

#[tokio::test]
async fn brokered_queue_history_and_media_remove_work() {
    let m = manifest_for(Flavour::Chaptarr, &BOTH);
    assert!(m.problems().is_empty(), "{:?}", m.problems());
    let scoped: Vec<_> = m.offers.iter().filter(|o| !o.media_types.is_empty()).collect();
    assert_eq!(
        scoped.iter().map(|o| o.capability.as_str()).collect::<Vec<_>>(),
        ["queue", "history", "media.remove", "problem.report"]
    );
    assert!(scoped.iter().all(|o| o.media_types == vec!["book", "audiobook"]));

    let up = Upstream::start(|asked| {
        if asked.is("GET", "/api/v1/queue") {
            Answer::json(json!({"records":[
                {
                    "id": 51, "title": "Dune.epub", "status": "downloading",
                    "size": 100.0, "sizeleft": 25.0, "timeleft": "00:01:00",
                    "protocol": "torrent", "downloadClient": "qBittorrent",
                    "book": {"title": "Dune", "mediaType": "ebook"}
                },
                {
                    "id": 52, "title": "Project Hail Mary.m4b", "status": "completed",
                    "trackedDownloadState": "importing", "size": 500.0, "sizeleft": 0.0,
                    "book": {"title": "Project Hail Mary", "mediaType": "audiobook"}
                }
            ]}))
        } else if asked.is("GET", "/api/v1/history") {
            Answer::json(json!({"records":[
                {
                    "id": 61, "sourceTitle": "Dune.epub", "eventType": "bookFileImported",
                    "date": "2026-11-26T03:00:00Z", "quality": {"quality": {"name": "EPUB"}},
                    "book": {"title": "Dune", "mediaType": "ebook"}
                },
                {
                    "id": 62, "sourceTitle": "Old.m4b", "eventType": "bookFileDeleted",
                    "date": "2026-11-25T10:00:00Z",
                    "book": {"title": "Old", "mediaType": "audiobook"}
                }
            ]}))
        } else if asked.is("GET", "/api/v1/bookfile") && asked.query_value("bookId").as_deref() == Some("42") {
            Answer::json(json!([{"id": 3, "bookId": 42, "path": "/books/ebooks/Le Guin/Left Hand.epub", "size": 100}]))
        } else if asked.is("GET", "/api/v1/book") {
            Answer::json(json!([library_ebook()]))
        } else if asked.is("DELETE", "/api/v1/book/42") || asked.is("POST", "/api/v1/command") {
            Answer::status(200)
        } else {
            Answer::status(404)
        }
    })
    .await;

    let plugin = Managed(Readarr::default());
    let cfg = chaptarr(up.url());

    let q_all = plugin.capability(&cfg, "queue", json!({})).await.unwrap();
    assert_eq!(q_all["items"].as_array().unwrap().len(), 2);
    assert_eq!(q_all["items"][0]["media_type"], "book");
    assert_eq!(q_all["items"][0]["progress"], 75.0);
    assert_eq!(q_all["items"][1]["media_type"], "audiobook");
    assert_eq!(q_all["items"][1]["status"], "importing");

    let q_ab = plugin.capability(&cfg, "queue", json!({"media_type": "audiobook"})).await.unwrap();
    assert_eq!(q_ab["items"].as_array().unwrap().len(), 1);

    let h = plugin.capability(&cfg, "history", json!({"media_type": "book"})).await.unwrap();
    assert_eq!(h["items"].as_array().unwrap().len(), 1);
    assert_eq!(h["items"][0]["event_type"], "imported");
    assert_eq!(h["items"][0]["quality"], "EPUB");

    assert!(matches!(
        plugin
            .capability(
                &cfg,
                "media.remove",
                json!({"plugin": "other", "media_type": "book", "item_id": "hc:1001|hc:77"})
            )
            .await,
        Err(PluginError::Unsupported)
    ));
    let rem = plugin
        .capability(
            &cfg,
            "media.remove",
            json!({"media_type": "book", "item_id": "hc:1001|hc:77", "delete_files": true}),
        )
        .await
        .unwrap();
    assert_eq!(rem["deleted_files"], true);
    assert!(
        up.asked()
            .iter()
            .any(|a| a.is("DELETE", "/api/v1/book/42") && a.query_value("deleteFiles").as_deref() == Some("true"))
    );

    // Looked up by its item id, and searched again when it's reported.
    let found = plugin.item(&cfg, "book", "hc:1001|hc:77").await.unwrap().expect("in the library");
    assert_eq!(found.id, "hc:1001|hc:77");
    // With its files, named within its author's folder.
    assert_eq!((found.files[0].name.as_str(), found.files[0].size_bytes), ("Left Hand.epub", Some(100)));
    assert!(plugin.item(&cfg, "book", "hc:9|hc:9").await.unwrap().is_none());
    let report = |item: &str| json!({"media_type": "book", "item_id": item, "message": "Pages missing"});
    let handled = plugin.capability(&cfg, "problem.report", report("hc:1001|hc:77")).await.unwrap();
    assert_eq!((handled["handled"].as_bool(), handled["action"].as_str()), (Some(true), Some("search_triggered")));
    let searched = up.asked().into_iter().find(|a| a.is("POST", "/api/v1/command")).expect("a search");
    assert_eq!(searched.json()["name"], "BookSearch");
    assert_eq!(searched.json()["bookIds"], json!([42]));
    let unknown = plugin.capability(&cfg, "problem.report", report("hc:9|hc:9")).await.unwrap();
    assert_eq!(unknown["handled"], false);
}
