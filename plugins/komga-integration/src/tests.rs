use palantarr_media_server::testing;

use super::*;

/// A Komga at `url`, its API key `k`.
fn key_k(url: &str) -> Config {
    Config { url: url.to_owned(), auth: Auth::ApiKey("k".into()), public_url: None, media_root: None }
}

#[test]
fn manifest_and_docs_are_valid() {
    let p = Komga::default();
    let m = p.manifest();
    assert!(m.problems().is_empty());
    assert_eq!(testing::scoped(&m), [("discover", SERVES.to_vec()), ("progress", SERVES.to_vec())]);
    assert!(p.doc_file("README.md").is_some());
}

#[test]
fn a_series_people_publisher_and_genres_are_its_tags_whatever_its_type() {
    let libs = HashMap::from([("L1".to_owned(), "Comics".to_owned()), ("L2".to_owned(), "Books".to_owned())]);
    let series = |library: &str| -> SeriesDto {
        serde_json::from_value(json!({"id":"S1","libraryId":library,"name":"Lanterns",
            "metadata":{"title":"Lanterns","publisher":"Hollow Press","genres":["Fantasy"]},
            "booksMetadata":{"authors":[{"name":"Ann One","role":"writer"},{"name":"Bo Two","role":"penciller"},
                {"name":"Cy Three","role":"inker"},{"name":"Di Four","role":"letterer"},{"name":"Ann One","role":"cover"}]}}))
        .unwrap()
    };
    let comic = to_item(&series("L1"), &libs, &Files::new(), None);
    assert_eq!(comic.media_type, "comic");
    let f = &comic.fields;
    assert_eq!((&f["author"], &f["artist"]), (&json!(["Ann One"]), &json!(["Bo Two", "Cy Three"])));
    assert_eq!((&f["publisher"], &f["genre"]), (&json!(["Hollow Press"]), &json!(["Fantasy"])));
    let book = to_item(&series("L2"), &libs, &Files::new(), None);
    assert_eq!(book.media_type, "book");
    let credits = |i: &Item| (i.fields["author"].clone(), i.fields["artist"].clone());
    assert_eq!(credits(&book), credits(&comic), "a book's credits are its author and artist too");
    let m = Komga::default().manifest();
    for i in [&comic, &book] {
        let declared = &m.media_types.iter().find(|t| t.id == i.media_type).unwrap().fields;
        assert!(i.fields.keys().all(|k| declared.iter().any(|d| d.id == *k)), "{:?}", i.fields);
        let tags = [Field::author(), Field::artist(), Field::publisher(), Field::genre()];
        assert!(tags.iter().all(|t| declared.contains(t)), "{declared:?}");
    }
}

#[tokio::test]
async fn api_key_library_calendar_search_and_dataset_work() {
    use palantarr_sdk::testing::{Answer, Upstream};
    let up = Upstream::start(|asked| {
        if asked.header("x-api-key") != Some("k123") {
            Answer::status(401)
        } else if asked.is("GET", "/api/v1/libraries") {
            Answer::json(json!([{"id":"L1","name":"Manga"},{"id":"L2","name":"DC Comics"}]))
        } else if asked.is("GET", "/api/v1/series/S2") {
            Answer::json(json!({"id":"S2","libraryId":"L2","name":"Batman","booksCount":12,"booksReadCount":3,"metadata":{"title":"Batman"}}))
        } else if asked.is("GET", "/api/v1/series/S9") {
            Answer::status(404)
        } else if asked.is("GET", "/api/v1/series") {
            Answer::json(json!({"content":[
                {"id":"S1","libraryId":"L1","name":"Berserk","created":"2026-11-18T00:00:00Z","booksCount":41,"booksReadCount":10,"booksUnreadCount":31,"metadata":{"title":"Berserk","publisher":"Dark Horse","readingDirection":"RIGHT_TO_LEFT","status":"ONGOING","genres":["Dark Fantasy"],"ageRating":16}},
                {"id":"S2","libraryId":"L2","name":"Batman","created":"2026-10-01T00:00:00Z","booksCount":12,"booksReadCount":12,"booksUnreadCount":0,"metadata":{"title":"Batman","publisher":"DC","status":"ENDED"}}
            ]}))
        } else {
            Answer::status(404)
        }
    })
    .await;
    let url = up.url().to_owned();
    let plugin = Komga::default();
    let cfg = Config {
        url,
        auth: Auth::ApiKey("k123".into()),
        public_url: Some("https://komga.example".into()),
        media_root: None,
    };
    assert!(plugin.check_upstream(&cfg).await.ok);
    let manga = plugin.library(&cfg, LibraryQuery::of("manga")).await.unwrap();
    assert_eq!(manga.len(), 1);
    assert_eq!(manga[0].title, "Berserk");
    assert!(
        manga[0].fields.contains_key("release_status") && !manga[0].fields.contains_key("status"),
        "not a manager's"
    );
    let dated = palantarr_sdk::testing::one_dated(&plugin, &cfg, CalendarQuery::month(2026, 11).unwrap()).await;
    assert_eq!(dated.content_rating.and_then(|r| r.min_age), Some(16));
    let hits = plugin.search(&cfg, SearchQuery::new("berserk")).await.unwrap();
    assert_eq!(hits.len(), 2);
    let FillData::List { items } = plugin.fill(&cfg, "recent", Default::default()).await.unwrap() else { panic!() };
    assert_eq!(items.len(), 2);
    let ds = plugin.dataset(&cfg, "series").await.unwrap();
    assert_eq!(ds.rows.len(), 2);
    assert_eq!(ds.rows[0]["media_type"], "manga");
    assert_eq!(ds.rows[1]["media_type"], "comic");

    // Brokered `discover` and `progress` capabilities.
    let disc = plugin.discover(&cfg, json!({"media_type": "manga"})).await.unwrap();
    let lists = disc["lists"].as_array().unwrap();
    assert_eq!(lists.len(), 1);
    assert_eq!(lists[0]["id"], "recent");
    assert_eq!(lists[0]["items"].as_array().unwrap().len(), 1);
    assert_eq!(lists[0]["items"][0]["title"], "Berserk");
    assert_eq!(lists[0]["items"][0]["content_rating"]["min_age"], 16);
    assert!(plugin.discover(&cfg, json!({"list": "popular"})).await.unwrap()["lists"].as_array().unwrap().is_empty());
    assert!(matches!(plugin.discover(&cfg, json!({"list": "bogus"})).await, Err(PluginError::BadRequest(_))));

    let w_items = palantarr_sdk::testing::progressed(&plugin, &cfg).await;
    assert_eq!(w_items.len(), 2);
    assert_eq!(w_items[0]["item_id"], "S1");
    assert_eq!(w_items[0]["finished"], false);
    assert_eq!(w_items[0]["count"], 10);
    assert_eq!(w_items[0]["position"], 10.0 / 41.0, "10 of 41 read");
    assert!(w_items[0]["last_at"].as_str().is_some());
    assert_eq!(w_items[1]["item_id"], "S2");
    assert_eq!(w_items[1]["finished"], true);
    assert_eq!(w_items[1]["count"], 12);
    assert!(w_items[1].get("position").is_none(), "finished");

    // Those taken up: Komga is asked for the read ones alone.
    let before = up.asked().len();
    plugin.progress(&cfg, json!({"taken_up": true})).await.unwrap();
    let asked = &up.asked()[before];
    assert_eq!((asked.path.as_str(), asked.query.matches("read_status=").count()), ("/api/v1/series", 2));
    assert!(asked.query.contains("read_status=READ&read_status=IN_PROGRESS"), "{}", asked.query);

    // Some series: theirs alone, not every series.
    let before = up.asked().len();
    let some = plugin.progress(&cfg, json!({"items": ["S2", "S9", "not/an/id"]})).await.unwrap();
    let some = some["items"].as_array().unwrap();
    assert_eq!(some.len(), 1, "{some:?}");
    assert_eq!(
        (&some[0]["item_id"], &some[0]["media_type"], &some[0]["count"]),
        (&json!("S2"), &json!("comic"), &json!(3))
    );
    let paths: Vec<String> = up.asked().into_iter().skip(before).map(|a| a.path).collect();
    assert_eq!(paths, ["/api/v1/series/S2", "/api/v1/series/S9", "/api/v1/libraries"]);
}

#[tokio::test]
async fn every_series_is_had_however_many() {
    use palantarr_sdk::testing::{Answer, Upstream};
    // As Komga pages: 20 unless told, or all of them when asked unpaged.
    let up = Upstream::start(|asked| {
        let paged = |all: Vec<Value>| {
            let size = asked.query_value("size").map_or(20, |s| s.parse().unwrap());
            let whole = asked.query_value("unpaged").as_deref() == Some("true");
            let shown: Vec<_> = all.into_iter().take(if whole { usize::MAX } else { size }).collect();
            Answer::json(json!({ "content": shown }))
        };
        let series = |n: usize| {
            json!({"id":format!("S{n}"),"libraryId":"L1","name":format!("Series {n}"),"booksCount":600,
                                       "created":"2026-11-18T00:00:00Z"})
        };
        match asked.path.as_str() {
            "/api/v1/libraries" => Answer::json(json!([{"id":"L1","name":"Comics"}])),
            "/api/v1/series" => paged((0..501).map(series).collect()),
            "/api/v1/series/S1/books" => {
                paged((0..501).map(|n| json!({"id":format!("B{n}"),"name":format!("Book {n}")})).collect())
            }
            _ => Answer::status(404),
        }
    })
    .await;
    let (plugin, cfg) = (Komga::default(), key_k(up.url()));
    assert_eq!(plugin.library(&cfg, LibraryQuery::default()).await.unwrap().len(), 501);
    assert_eq!(plugin.dataset(&cfg, "series").await.unwrap().rows.len(), 501);
    assert_eq!(palantarr_sdk::testing::progressed(&plugin, &cfg).await.len(), 501);
    assert_eq!(plugin.calendar(&cfg, CalendarQuery::month(2026, 11).unwrap()).await.unwrap().len(), 501);
    let assets = plugin.assets(&cfg, "comic", "S1").await.unwrap().assets;
    assert_eq!(assets.iter().filter(|a| a.part_id.is_some()).count(), 501);
    assert_eq!(plugin.search(&cfg, SearchQuery::new("series")).await.unwrap().len(), 30, "a search's best alone");
}

#[tokio::test]
async fn a_series_or_book_gone_from_komgas_disk_isnt_had() {
    use palantarr_sdk::testing::{Answer, Upstream};
    // Komga keeps both, `deleted`, until its trash is emptied.
    let up = Upstream::start(|asked| {
        let series = |id: &str, deleted: bool| {
            json!({"id":id,"libraryId":"L1","name":id,"booksCount":1,"created":"2026-11-18T00:00:00Z","deleted":deleted})
        };
        match asked.path.as_str() {
            "/api/v1/libraries" => Answer::json(json!([{"id":"L1","name":"Comics"}])),
            "/api/v1/series" | "/api/v1/series/new" => {
                Answer::json(json!({"content":[series("KEPT", false), series("GONE", true)]}))
            }
            "/api/v1/series/GONE" => Answer::json(series("GONE", true)),
            "/api/v1/series/KEPT/books" => Answer::json(json!({"content":[
                {"id":"B1","name":"One","deleted":false}, {"id":"B2","name":"Two","deleted":true}]})),
            _ => Answer::status(404),
        }
    })
    .await;
    let (plugin, cfg) = (Komga::default(), key_k(up.url()));
    let held = plugin.library(&cfg, LibraryQuery::default()).await.unwrap();
    assert_eq!(held.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["KEPT"]);
    assert_eq!(plugin.search(&cfg, SearchQuery::new("e")).await.unwrap().len(), 1);
    assert_eq!(plugin.recent(&cfg, 5).await.unwrap().len(), 1);
    let new = plugin.discover(&cfg, json!({"media_type": "comic"})).await.unwrap();
    assert_eq!(new["lists"][0]["items"].as_array().unwrap().len(), 1, "{new}");
    let gone = plugin.progress(&cfg, json!({"items": ["GONE"]})).await.unwrap();
    assert_eq!(gone["items"], json!([]));
    let assets = plugin.assets(&cfg, "comic", "KEPT").await.unwrap().assets;
    let books: Vec<&str> = assets.iter().filter_map(|a| a.part_id.as_deref()).collect();
    assert_eq!(books, ["B1"]);
}

#[tokio::test]
async fn a_series_cover_is_streamed_through_the_plugin_with_its_credentials() {
    use palantarr_sdk::testing::{Answer, Upstream};
    let up = Upstream::start(|asked| {
        if asked.header("x-api-key") != Some("k") {
            Answer::status(401)
        } else if asked.is("GET", "/api/v1/libraries") {
            Answer::json(json!([{"id":"L1","name":"Manga"}]))
        } else if asked.is("GET", "/api/v1/series/S1/thumbnail") {
            Answer::text("image/png", "THUMB").with_header("etag", "\"t1\"")
        } else if asked.path == "/api/v1/series" {
            Answer::json(json!({"content":[{"id":"S1","libraryId":"L1","name":"Berserk","booksCount":1,"created":"2026-03-01T12:00:00Z"}]}))
        } else {
            Answer::status(404)
        }
    })
    .await;
    let plugin = Komga::default();
    let cfg = key_k(up.url());
    let items = plugin.library(&cfg, LibraryQuery::default()).await.unwrap();
    assert_eq!(items[0].image.as_deref(), Some("plugin-image:series/S1"));
    assert!(items[0].added_at.is_some(), "when it came in");

    let img = plugin.image(&cfg, "series/S1", ImageSize::Card).await.unwrap().unwrap();
    assert_eq!((img.content_type.as_str(), img.body.as_slice()), ("image/png", b"THUMB".as_slice()));
    assert_eq!(img.etag.as_deref(), Some("\"t1\""));
    assert!(plugin.image(&cfg, "series/S2", ImageSize::Card).await.unwrap().is_none(), "Komga has none");
    assert!(plugin.image(&cfg, "series/../S1", ImageSize::Card).await.unwrap().is_none());
    assert!(plugin.image(&cfg, "book/S1", ImageSize::Card).await.unwrap().is_none());
}

#[tokio::test]
async fn lists_and_streams_komga_assets_over_mock_http() {
    use palantarr_sdk::testing::{Answer, Upstream};
    let up = Upstream::start(|asked| {
        if asked.is("GET", "/api/v1/series/S1/books") {
            Answer::json(json!({
                    "content": [{
                        "id": "B1",
                        "name": "Berserk v01",
                        "sizeBytes": 8192,
                        "media": { "mediaType": "application/zip" }
                    }]
            }))
        } else if asked.is("GET", "/api/v1/books/B1/file") {
            Answer::text("application/octet-stream", "CBZBYTES")
        } else if asked.is("GET", "/api/v1/series/S1/thumbnail") {
            Answer::text("image/jpeg", "THUMBBYTES")
        } else if asked.is("GET", "/api/v1/series/S1") {
            Answer::json(json!({
                    "id": "S1",
                    "libraryId": "L1",
                    "name": "Berserk",
                    "booksCount": 1,
                    "metadata": { "title": "Berserk", "publisher": "Dark Horse" }
            }))
        } else {
            Answer::status(404)
        }
    })
    .await;
    let plugin = Komga::default();
    let cfg = key_k(up.url());
    let res = plugin.assets(&cfg, "manga", "S1").await.unwrap();
    assert_eq!(res.assets.len(), 3);
    assert_eq!(res.assets[0].role, AssetRole::Primary);
    assert_eq!(res.assets[0].filename, "Berserk v01.cbz");
    assert_eq!(res.assets[1].role, AssetRole::Artwork);
    assert_eq!(res.assets[2].role, AssetRole::Metadata);

    assert_eq!(palantarr_sdk::testing::asset_bytes(&plugin, &cfg, &res.assets[0].id).await, b"CBZBYTES");
    assert_eq!(palantarr_sdk::testing::asset_bytes(&plugin, &cfg, &res.assets[1].id).await, b"THUMBBYTES");
    assert!(
        String::from_utf8_lossy(&palantarr_sdk::testing::asset_bytes(&plugin, &cfg, &res.assets[2].id).await)
            .contains("Dark Horse")
    );
}

/// The policies go by what `lookup` says of a title asked for by its id.
#[tokio::test]
async fn a_series_looked_up_is_as_the_library_has_it_its_age_rating_too() {
    use palantarr_sdk::testing::{Answer, Upstream};
    let series = |id: &str, deleted: bool| {
        json!({"id":id,"libraryId":"L1","name":id,"booksCount":1,"deleted":deleted,
            "created":"2026-11-18T00:00:00Z","metadata":{"title":id,"ageRating":18}})
    };
    let up = Upstream::start(move |asked| match asked.path.as_str() {
        "/api/v1/libraries" => Answer::json(json!([{"id":"L1","name":"Books"}])),
        "/api/v1/series" => Answer::json(json!({"content":[series("KEPT", false)]})),
        "/api/v1/series/KEPT" => Answer::json(series("KEPT", false)),
        "/api/v1/series/GONE" => Answer::json(series("GONE", true)),
        "/api/v1/series/BROKEN" => Answer::status(500),
        _ => Answer::status(404),
    })
    .await;
    let (plugin, cfg) = (Komga::default(), key_k(up.url()));
    let held = plugin.library(&cfg, LibraryQuery::default()).await.unwrap().remove(0);
    assert_eq!(held.content_rating.as_ref().and_then(|r| r.min_age), Some(18));
    assert_eq!(plugin.item(&cfg, "book", "KEPT").await.unwrap(), Some(held.clone()));
    for none in ["GONE", "OTHER", "not/an/id"] {
        assert_eq!(plugin.item(&cfg, "book", none).await.unwrap(), None, "{none}");
    }
    assert!(plugin.item(&cfg, "book", "BROKEN").await.is_err(), "unsure isn't unrated");
    assert!(plugin.manifest().offers(service::LOOKUP));
}

/// What a viewer opens is an item's one file: the reader's offered by what
/// that is.
#[tokio::test]
async fn a_series_of_one_book_opens_in_the_viewers_of_its_file() {
    use palantarr_sdk::{
        content_types::{CBZ, EPUB, PDF},
        testing::{Answer, Upstream},
    };
    let held = [
        ("EPUB", 1, "application/epub+zip"),
        ("PDF", 1, "application/pdf"),
        ("CBZ", 1, "application/zip"),
        // Its pages aren't listed, which is how a RAR's are read.
        ("CBR", 1, "application/x-rar-compressed; version=4"),
        ("UNREAD", 1, ""),
        ("RUN", 2, "application/zip"),
    ];
    let up = Upstream::start(move |asked| {
        let book = |(id, _, kind): &(&str, i64, &str)| json!({"id":format!("B-{id}"),"seriesId":id,"name":id,"media":{"mediaType":kind}});
        match asked.path.as_str() {
            "/api/v1/libraries" => Answer::json(json!([])),
            "/api/v1/series" => Answer::json(json!({"content": held.map(|(id, n, _)| json!({"id":id,"libraryId":"L1","name":id,"booksCount":n}))})),
            "/api/v1/books/list" => {
                let wanted = asked.json()["condition"]["anyOf"].clone();
                let named = |id: &str| wanted.as_array().unwrap().iter().any(|w| w == &json!({"seriesId":{"operator":"is","value":id}}));
                assert!(!named("RUN"), "only what a viewer opens is asked about");
                Answer::json(json!({"content": held.iter().filter(|h| named(h.0)).map(book).collect::<Vec<_>>()}))
            }
            path => match held.iter().find(|h| path == format!("/api/v1/series/{}/books", h.0)) {
                Some(h) => Answer::json(json!({"content":[book(h)]})),
                None => Answer::status(404),
            },
        }
    })
    .await;
    let (plugin, cfg) = (Komga::default(), key_k(up.url()));
    let items = plugin.library(&cfg, LibraryQuery::default()).await.unwrap();
    let opens: Vec<_> = items.iter().map(|i| (i.id.as_str(), i.asset_types.join(","))).collect();
    let of = |id, types: &str| (id, types.to_owned());
    assert_eq!(
        opens,
        [of("EPUB", EPUB), of("PDF", PDF), of("CBZ", CBZ), of("CBR", ""), of("UNREAD", ""), of("RUN", "")]
    );
    // The viewer goes by its file's own type too.
    let file = async |id: &str| plugin.assets(&cfg, "comic", id).await.unwrap().assets.remove(0);
    assert_eq!((file("CBZ").await.content_type.as_str(), file("CBZ").await.filename.as_str()), (CBZ, "CBZ.cbz"));
    assert_eq!(file("CBR").await.filename, "CBR.cbr");
}

/// One whose Komga can't be asked for books by their series still lists.
#[tokio::test]
async fn a_komga_without_the_list_of_books_offers_its_own_reader_alone() {
    use palantarr_sdk::testing::{Answer, Upstream};
    let up = Upstream::start(|asked| match asked.path.as_str() {
        "/api/v1/libraries" => Answer::json(json!([])),
        "/api/v1/series" => Answer::json(json!({"content":[{"id":"S1","libraryId":"L1","name":"One","booksCount":1}]})),
        _ => Answer::status(404),
    })
    .await;
    let items = Komga::default().library(&key_k(up.url()), LibraryQuery::default()).await.unwrap();
    assert_eq!((items.len(), items[0].asset_types.len()), (1, 0));
}
