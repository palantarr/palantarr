use super::*;
use palantarr_arr_client::integration::Managed;
use palantarr_sdk::{ImageSize, testing::everyones_library};

fn authors() -> Vec<Author> {
    serde_json::from_value(json!([{ "id": 7, "authorName": "Ursula K. Le Guin", "foreignAuthorId": "4024" }]))
        .expect("authors")
}

/// A library row, as Readarr lists it: its author by Readarr id only.
fn library_book() -> Value {
    json!({
        "id": 42, "authorId": 7, "foreignBookId": "1001", "title": "The Left Hand of Darkness", "titleSlug": "1001",
        "overview": "Winter.", "releaseDate": "1969-03-01T00:00:00Z", "seriesTitle": "Hainish Cycle",
        "genres": ["Science Fiction"], "ratings": {"votes": 9, "value": 4.18},
        "images": [{"coverType": "cover", "url": "/MediaCover/Books/42/cover.jpg?lastWrite=1", "remoteUrl": "https://img/lhd.jpg"}],
        "pageCount": 304, "statistics": {"bookFileCount": 1, "sizeOnDisk": 100}
    })
}

/// A lookup result for a work: its author, and editions.
fn lookup_book() -> Value {
    json!({
        "foreignBookId": "2002", "title": "The Dispossessed", "releaseDate": "1974-05-01T00:00:00Z",
        "author": {"authorName": "Ursula K. Le Guin", "foreignAuthorId": "4024"},
        "remoteCover": "https://img/disp.jpg",
        "editions": [
            {"foreignEditionId": "e1", "title": "The Dispossessed", "monitored": false},
            {"foreignEditionId": "e2", "title": "The Dispossessed (Harper)", "monitored": true}
        ]
    })
}

#[test]
fn a_library_book_maps_with_its_author_from_the_authors() {
    let b = book(library_book());
    let i = item(&b, Format::Ebook, &authors(), Some("https://readarr.example")).unwrap();
    assert_eq!((i.id.as_str(), i.media_type.as_str()), ("1001|4024", "book"));
    assert!(i.available);
    assert_eq!(i.subtitle.as_deref(), Some("Ursula K. Le Guin · 1969"));
    assert_eq!(i.image.as_deref(), Some("plugin-image:Books/42/cover.jpg"), "Readarr's own copy");
    assert_eq!(i.link.as_deref(), Some("https://readarr.example/book/1001"));
    assert_eq!((i.fields["rating"].as_f64(), i.fields["pages"].as_i64()), (Some(4.2), Some(304)));
    let declared: Vec<String> = fields(Format::Ebook).into_iter().map(|f| f.id).collect();
    assert!(i.fields.keys().all(|k| declared.contains(k)));
    assert_eq!(b.status(), RequestStatus::Available);
    // Without its author, it can't be requested or matched.
    assert!(item(&b, Format::Ebook, &[], None).is_none());
}

#[test]
fn an_audiobook_instance_serves_audiobooks_without_pages() {
    let b = book(library_book());
    let i = item(&b, Format::Audiobook, &authors(), None).unwrap();
    assert_eq!(i.media_type, "audiobook");
    assert!(!i.fields.contains_key("pages"));
    assert_eq!(configured_format(Some("audiobook")).unwrap(), Format::Audiobook);
    assert_eq!(configured_format(None).unwrap(), Format::Ebook);
    assert!(configured_format(Some("comic")).is_err());
}

#[test]
fn a_lookup_result_has_no_cover_of_its_own_and_isnt_in_the_library() {
    let b = book(lookup_book());
    let i = item(&b, Format::Ebook, &[], Some("https://r")).unwrap();
    assert_eq!(i.id, "2002|4024");
    assert_eq!(i.image, None, "where it was found is another's to give");
    assert!(i.link.is_none() && !b.in_library());
    assert_eq!(b.status(), RequestStatus::Requested);
}

#[test]
fn releases_in_range_become_entries_labelled_by_format() {
    let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day).unwrap();
    let mut v = lookup_book();
    v["releaseDate"] = json!("2026-12-08T00:00:00Z");
    let e = entry(&book(v.clone()), &[Format::Ebook], d(2026, 12, 1), d(2026, 12, 31), None).unwrap();
    assert_eq!((e.media_type.as_str(), e.label.as_str()), ("book", "Published"));
    assert_eq!(e.subtitle.as_deref(), Some("Ursula K. Le Guin"));
    let a = entry(&book(v.clone()), &[Format::Audiobook], d(2026, 12, 1), d(2026, 12, 31), None).unwrap();
    assert_eq!(a.label, "Audiobook release");
    assert!(entry(&book(v), &[Format::Ebook], d(2027, 1, 1), d(2027, 1, 31), None).is_none());
}

#[test]
fn requests_are_for_this_instances_format_with_both_ids() {
    let r = |t: &str, id: &str| ItemRef::new(t, id);
    let ebooks = &[Format::Ebook];
    assert_eq!(parse_ref(&r("book", "1001|4024"), ebooks).unwrap(), (Format::Ebook, "1001".into(), "4024".into()));
    assert!(parse_ref(&r("audiobook", "1001|4024"), ebooks).is_err());
    assert!(parse_ref(&r("book", "1001"), ebooks).is_err());
    assert!(parse_ref(&r("book", "1001|"), ebooks).is_err());
}

#[test]
fn an_add_monitors_one_edition_and_not_the_author() {
    let named = |id, path: &str| Named { id, name: String::new(), path: path.into() };
    let body = add_body(lookup_book(), &named(3, ""), &named(5, ""), &named(1, "/books")).unwrap();
    let monitored: Vec<&str> = body["editions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["monitored"] == true)
        .map(|e| e["foreignEditionId"].as_str().unwrap())
        .collect();
    assert_eq!(monitored, ["e2"]);
    assert_eq!(body["monitored"], true);
    assert_eq!(body["addOptions"]["searchForNewBook"], true);
    let a = &body["author"];
    assert_eq!((a["qualityProfileId"].as_i64(), a["metadataProfileId"].as_i64()), (Some(3), Some(5)));
    assert_eq!(a["rootFolderPath"], "/books");
    assert_eq!((a["monitored"].as_bool(), a["addOptions"]["monitor"].as_str()), (Some(false), Some("none")));
    // With none chosen, the first; with none at all, a clear error.
    let mut v = lookup_book();
    v["editions"][1]["monitored"] = json!(false);
    let body = add_body(v.clone(), &named(3, ""), &named(5, ""), &named(1, "/b")).unwrap();
    assert_eq!(body["editions"][0]["monitored"], true);
    v["editions"] = json!([]);
    assert!(add_body(v, &named(3, ""), &named(5, ""), &named(1, "/b")).is_err());
}

#[test]
fn its_manifest_is_valid() {
    let m = Managed(Readarr::default()).manifest();
    palantarr_sdk::testing::requires(&m, &["url", "apiKey"]);
    assert_eq!(m.name, "Readarr");
    assert_eq!(m.media_types.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["book"]);
    assert_eq!(m.media_types[0].browse_by.as_deref(), Some("genre"));
    let scoped: Vec<_> = m.offers.iter().filter(|o| !o.media_types.is_empty()).collect();
    assert_eq!(
        scoped.iter().map(|o| o.capability.as_str()).collect::<Vec<_>>(),
        ["queue", "history", "media.remove", "problem.report"]
    );
    assert!(scoped.iter().all(|o| o.media_types == ["book"]));
}

/// A Readarr: its library, authors, lookup, profiles, queue and
/// history; it keeps what it's asked, posts and deletes included.
async fn fake_readarr() -> Upstream {
    Upstream::start(|asked| {
        let lookup = |term: Option<String>| match term.as_deref() {
            Some("work:2002" | "dispossessed") => json!([lookup_book()]),
            _ => json!([]),
        };
        if asked.is("GET", "/MediaCover/Books/42/cover.jpg") && asked.header("x-api-key") == Some("k") {
            Answer::text("image/jpeg", "COVER").with_header("etag", "\"c1\"")
        } else if asked.is("POST", "/api/v1/book") {
            Answer::json(asked.json())
        } else if asked.is("DELETE", "/api/v1/book/") {
            Answer::json(json!({}))
        } else if asked.is("GET", "/api/v1/book/lookup") {
            Answer::json(lookup(asked.query_value("term")))
        } else if asked.is("GET", "/api/v1/bookfile") {
            Answer::json(json!([]))
        } else if asked.is("GET", "/api/v1/book") {
            // Readarr's slug for a book is its foreign id.
            let slug = asked.query_value("titleSlug");
            Answer::json(if slug.is_none_or(|s| s == "1001") { json!([library_book()]) } else { json!([]) })
        } else if asked.is("GET", "/api/v1/author/7") {
            Answer::json(json!({ "id": 7, "authorName": "Ursula K. Le Guin", "foreignAuthorId": "4024" }))
        } else if asked.is("GET", "/api/v1/author") {
            Answer::json(json!([{ "id": 7, "authorName": "Ursula K. Le Guin", "foreignAuthorId": "4024" }]))
        } else if asked.is("GET", "/api/v1/qualityprofile") {
            Answer::json(json!([{ "id": 1, "name": "eBook" }, { "id": 3, "name": "Spoken" }]))
        } else if asked.is("GET", "/api/v1/metadataprofile") {
            Answer::json(json!([{ "id": 5, "name": "Standard" }]))
        } else if asked.is("GET", "/api/v1/rootfolder") {
            Answer::json(json!([{ "id": 1, "name": "Books", "path": "/books" }]))
        } else if asked.is("GET", "/api/v1/queue") {
            Answer::json(json!({ "records": [{
                "id": 51, "title": "Dune.epub", "status": "downloading", "size": 100.0, "sizeleft": 25.0,
                "timeleft": "00:01:00", "protocol": "torrent", "downloadClient": "qBittorrent", "book": {"title": "Dune"}
            }]}))
        } else if asked.is("GET", "/api/v1/history") {
            Answer::json(json!({ "records": [
                { "id": 61, "sourceTitle": "Dune.epub", "eventType": "bookFileImported", "date": "2026-11-26T03:00:00Z",
                  "quality": {"quality": {"name": "EPUB"}}, "book": {"title": "Dune"} },
                { "id": 62, "sourceTitle": "Old.epub", "eventType": "grabbed", "date": "2026-11-25T10:00:00Z", "book": {"title": "Old"} }
            ]}))
        } else {
            Answer::status(404)
        }
    })
    .await
}

fn posted(up: &Upstream) -> Vec<Value> {
    up.asked().iter().filter(|a| a.is("POST", "/api/v1/book")).map(|a| a.json()).collect()
}

#[tokio::test]
async fn library_search_and_a_request_go_through_readarr() {
    let up = fake_readarr().await;
    let plugin = Managed(Readarr::default());
    let c = cfg(up.url(), json!({}));

    let lib = everyones_library(&plugin.manifest(), || plugin.library(&c, LibraryQuery::default())).await;
    assert_eq!(lib.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["1001|4024"]);
    let other = LibraryQuery::of("audiobook");
    assert!(plugin.library(&c, other).await.unwrap().is_empty());

    let found = plugin.search(&c, SearchQuery::new("dispossessed")).await.unwrap();
    assert_eq!(found.len(), 1);
    assert!(!found[0].in_library);

    // In the library already: nothing is added.
    let have = plugin.request(&c, ItemRef::new("book", "1001|4024")).await.unwrap();
    assert_eq!(have.status, RequestStatus::Available);
    assert!(posted(&up).is_empty());

    // A new work is looked up and added with one edition.
    let added = plugin.request(&c, ItemRef::new("book", "2002|4024")).await.unwrap();
    assert_eq!(added.status, RequestStatus::Approved);
    let body = posted(&up)[0].clone();
    assert_eq!(body["foreignBookId"], "2002");
    assert_eq!(body["author"]["rootFolderPath"], "/books");
    assert_eq!(body["editions"][1]["monitored"], true);

    // Unknown to the lookup: a clear error, nothing added.
    assert!(plugin.request(&c, ItemRef::new("book", "9999|4024")).await.is_err());
    assert_eq!(posted(&up).len(), 1);
}

/// One book is read by its slug (Readarr's is its foreign id), with its
/// author: not the whole library, nor every author.
#[tokio::test]
async fn one_book_is_read_by_its_slug_with_its_author_alone() {
    let up = fake_readarr().await;
    let plugin = Managed(Readarr::default());
    let c = cfg(up.url(), json!({}));
    let found = plugin.item(&c, "book", "1001|4024").await.expect("read").expect("in the library");
    assert_eq!(found.subtitle.as_deref(), Some("Ursula K. Le Guin · 1969"));
    assert!(plugin.item(&c, "book", "9|9").await.expect("read").is_none());
    let reads: Vec<String> = up
        .asked()
        .iter()
        .filter(|a| a.is("GET", "/api/v1/author") || a.path == "/api/v1/book")
        .map(|a| format!("{} {}", a.path, a.query_value("titleSlug").unwrap_or_default()))
        .collect();
    assert_eq!(reads, ["/api/v1/book 1001", "/api/v1/author/7 ", "/api/v1/book 9"]);
}

#[tokio::test]
async fn readarrs_own_covers_are_streamed_through_the_plugin_with_its_key() {
    let up = fake_readarr().await;
    let plugin = Managed(Readarr::default());
    let c = cfg(up.url(), json!({}));
    let lib = plugin.library(&c, LibraryQuery::default()).await.unwrap();
    let reference = lib[0].image.as_deref().and_then(|i| i.strip_prefix("plugin-image:")).unwrap();

    let img = plugin.image(&c, reference, ImageSize::Card).await.unwrap().unwrap();
    assert_eq!((img.content_type.as_str(), img.body.as_slice()), ("image/jpeg", b"COVER".as_slice()));
    assert_eq!(img.etag.as_deref(), Some("\"c1\""));
    assert!(plugin.image(&c, "Books/43/cover.jpg", ImageSize::Card).await.unwrap().is_none(), "none upstream");
    for bad in ["../Books/42/cover.jpg", "Books/../42/cover.jpg", "Books/x/cover.jpg", "Books/42/cover.exe"] {
        assert!(plugin.image(&c, bad, ImageSize::Card).await.unwrap().is_none(), "{bad}");
    }
}

#[tokio::test]
async fn queue_history_dataset_and_removal_are_this_instances_format() {
    let up = fake_readarr().await;
    let plugin = Managed(Readarr::default());
    let c = cfg(up.url(), json!({ "mediaType": "audiobook" }));

    let q = plugin.capability(&c, "queue", json!({})).await.unwrap();
    assert_eq!(q["items"][0]["media_type"], "audiobook");
    assert_eq!(q["items"][0]["progress"], 75.0);
    assert_eq!(plugin.capability(&c, "queue", json!({"media_type": "book"})).await.unwrap()["items"], json!([]));

    let h = plugin.capability(&c, "history", json!({"event_type": "imported"})).await.unwrap();
    assert_eq!(h["items"].as_array().unwrap().len(), 1);
    assert_eq!(h["items"][0]["quality"], "EPUB");

    let ds = plugin.dataset(&c, "books").await.unwrap();
    assert_eq!((&ds.rows[0]["author"], &ds.rows[0]["format"]), (&json!(["Ursula K. Le Guin"]), &json!("audiobook")));
    assert!(matches!(plugin.dataset(&c, "other").await, Err(PluginError::Unsupported)));

    assert!(matches!(
        plugin.capability(&c, "media.remove", json!({"media_type": "book", "item_id": "1001|4024"})).await,
        Err(PluginError::Unsupported)
    ));
    let rem = plugin
        .capability(
            &c,
            "media.remove",
            json!({"media_type": "audiobook", "item_id": "1001|4024", "delete_files": true}),
        )
        .await
        .unwrap();
    assert_eq!(rem["deleted_files"], true);
    let deleted: Vec<String> = up
        .asked()
        .iter()
        .filter(|a| a.is("DELETE", "/api/v1/book/"))
        .map(|a| format!("{}?deleteFiles={}", a.path, a.query_value("deleteFiles").unwrap_or_default()))
        .collect();
    assert_eq!(deleted, ["/api/v1/book/42?deleteFiles=true"]);
}
