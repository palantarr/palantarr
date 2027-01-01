use palantarr_media_server::testing;
use palantarr_sdk::testing::Answer;

use super::*;

/// An Audiobookshelf at `url`, its token `t`.
fn token_t(url: &str) -> Config {
    Config { url: url.to_owned(), key: "t".into(), public_url: None }
}

/// Its one library, of audiobooks.
fn one_library() -> Answer {
    Answer::json(json!({"libraries":[{"id":"lib1","name":"Audiobooks","mediaType":"book"}]}))
}

#[test]
fn manifest_and_docs_are_valid() {
    let p = Audiobookshelf::default();
    let m = p.manifest();
    assert!(m.problems().is_empty());
    let all = vec!["audiobook", "book", "podcast"];
    assert_eq!(testing::scoped(&m), [("discover", all.clone()), ("progress", all)]);
    assert!(p.doc_file("README.md").is_some());
}

#[tokio::test]
async fn search_is_audiobookshelf_s_own_per_library_not_the_whole_library_filtered() {
    use palantarr_sdk::testing::{Answer, Upstream};
    let up = Upstream::start(|asked| {
        if asked.is("GET", "/api/libraries/books/search") {
            // Matched by its subtitle, which isn't its title or author.
            Answer::json(json!({"book": [{"matchKey": "subtitle", "libraryItem": {
                "id": "li1", "mediaType": "book",
                "media": {"metadata": {"title": "Frankenstein", "authorName": "Mary Shelley"}, "numTracks": 1}
            }}]}))
        } else if asked.is("GET", "/api/libraries/casts/search") {
            Answer::json(json!({"podcast": []}))
        } else if asked.path == "/api/libraries" {
            Answer::json(json!({"libraries": [
                {"id": "books", "name": "Audiobooks", "mediaType": "book"},
                {"id": "casts", "name": "Podcasts", "mediaType": "podcast"}
            ]}))
        } else {
            Answer::status(500)
        }
    })
    .await;
    let cfg = token_t(up.url());
    let hits = Audiobookshelf::default().search(&cfg, SearchQuery::new("A Subtitle")).await.unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].item.title, "Frankenstein");
    assert_eq!(hits[0].item.media_type, "audiobook");
    let searched = up.asked().into_iter().find(|a| a.path == "/api/libraries/books/search").expect("a search");
    assert_eq!(searched.query_value("q").as_deref(), Some("A Subtitle"));
    assert!(!up.asked().iter().any(|a| a.path.ends_with("/items")), "the library isn't read whole");
}

/// The newest are asked of each library newest first, as many as are
/// wanted: the library isn't read whole for them.
#[tokio::test]
async fn the_newest_are_asked_for_not_the_whole_library() {
    use palantarr_sdk::testing::{Answer, Upstream};
    let up = Upstream::start(|asked| {
        if asked.is("GET", "/api/libraries/lib1/items") {
            let row = |id: &str, at: i64| json!({"id": id, "mediaType": "book", "addedAt": at, "media": {"metadata": {"title": id}}});
            Answer::json(json!({"results": [row("b2", 2), row("b1", 1)], "total": 900}))
        } else if asked.is("GET", "/api/libraries") {
            one_library()
        } else {
            Answer::status(404)
        }
    })
    .await;
    let cfg = token_t(up.url());
    let plugin = Audiobookshelf::default();
    let recent = plugin.recent(&cfg, 1).await.expect("the newest");
    assert_eq!(recent.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(), ["b2"]);
    plugin.discover(&cfg, json!({"limit": 2})).await.expect("discovered");
    let asked: Vec<_> = up
        .asked()
        .into_iter()
        .filter(|a| a.path.ends_with("/items"))
        .map(|a| ["limit", "page", "sort", "desc"].map(|k| a.query_value(k).unwrap_or_default()))
        .collect();
    let newest = |n: &str| [n.to_owned(), "0".into(), "addedAt".into(), "1".into()];
    assert_eq!(asked, [newest("1"), newest("2")]);
}

#[tokio::test]
async fn a_library_bigger_than_a_page_is_read_whole() {
    use palantarr_sdk::testing::{Answer, Upstream};
    const TOTAL: usize = PAGE + 3;
    let up = Upstream::start(|asked| {
        if asked.is("GET", "/api/libraries/lib1/items") {
            let page: usize = asked.query_value("page").and_then(|p| p.parse().ok()).unwrap_or(0);
            let limit: usize = asked.query_value("limit").and_then(|l| l.parse().ok()).unwrap_or(TOTAL);
            let results: Vec<_> = (page * limit..((page + 1) * limit).min(TOTAL))
                .map(|n| json!({"id": format!("ab{n}"), "mediaType": "book", "media": {"metadata": {"title": format!("Book {n}")}}}))
                .collect();
            Answer::json(json!({"results": results, "total": TOTAL, "limit": limit, "page": page}))
        } else if asked.is("GET", "/api/libraries") {
            one_library()
        } else {
            Answer::status(404)
        }
    })
    .await;
    let cfg = token_t(up.url());
    let all = Audiobookshelf::default().library(&cfg, LibraryQuery::default()).await.unwrap();
    assert_eq!(all.len(), TOTAL);
}

#[test]
fn an_ebook_without_a_recording_is_a_book() {
    let lib: LibraryDto = serde_json::from_value(json!({"id":"lib1","name":"Audiobooks","mediaType":"book"})).unwrap();
    let item = |media: Value| -> LibraryItemDto {
        serde_json::from_value(json!({"id":"i1","mediaType":"book","media":media})).unwrap()
    };
    let ebook = item(json!({"numTracks":0,"ebookFormat":"epub","metadata":{"title":"An Ebook"}}));
    let both = item(json!({"numTracks":1,"duration":60.0,"ebookFormat":"epub","metadata":{"title":"Both"}}));
    let recording = item(json!({"numTracks":1,"duration":60.0,"metadata":{"title":"A Recording"}}));
    assert_eq!(to_item(&ebook, &lib, None).media_type, "book");
    assert_eq!(to_item(&both, &lib, None).media_type, "audiobook");
    assert_eq!(to_item(&recording, &lib, None).media_type, "audiobook");
    let two = item(json!({"numTracks":1,"duration":5430.0,"metadata":{"title":"Two","authorName":"Ann One, Bo Two"}}));
    let fields = to_item(&two, &lib, None).fields;
    assert_eq!((&fields["author"], &fields["runtime"]), (&json!(["Ann One", "Bo Two"]), &json!(91)));
    let m = Audiobookshelf::default().manifest();
    assert!(m.media_types.iter().any(|t| t.id == "book"), "it declares the books it lists");
}

#[test]
fn an_items_people_series_publisher_and_genres_are_its_tags() {
    let lib: LibraryDto = serde_json::from_value(json!({"id":"lib1","name":"Audiobooks","mediaType":"book"})).unwrap();
    let it: LibraryItemDto = serde_json::from_value(json!({"id":"i1","mediaType":"book","media":{
        "numTracks":1,"duration":60.0,"metadata":{"title":"The Lantern Road","authorName":"Ann One",
        "narratorName":"Cy Three, Di Four","seriesName":"Lanterns #2, Roads","publisher":"Hollow Press",
        "genres":["Fantasy","Adventure"]}}}))
    .unwrap();
    let f = to_item(&it, &lib, None).fields;
    assert_eq!(f["author"], json!(["Ann One"]));
    assert_eq!(f["narrator"], json!(["Cy Three", "Di Four"]));
    assert_eq!(f["collection"], json!(["Lanterns", "Roads"]), "each series, without its place in it");
    assert_eq!(f["publisher"], json!(["Hollow Press"]));
    assert_eq!(f["genre"], json!(["Fantasy", "Adventure"]));
    let declared: Vec<String> = fields().into_iter().map(|f| f.id).collect();
    assert!(f.keys().all(|k| declared.contains(k)), "{f:?} against {declared:?}");
    for tag in [Field::author(), Field::narrator(), Field::collection(), Field::publisher(), Field::genre()] {
        assert!(fields().contains(&tag), "{tag:?}");
    }
}

#[test]
fn an_item_is_typed_by_what_it_holds_so_its_viewers_match() {
    let lib: LibraryDto = serde_json::from_value(json!({"id":"lib1","name":"Audiobooks","mediaType":"book"})).unwrap();
    let types = |media: Value| -> Vec<String> {
        let it: LibraryItemDto = serde_json::from_value(json!({"id":"i1","mediaType":"book","media":media})).unwrap();
        to_item(&it, &lib, None).asset_types
    };
    assert_eq!(types(json!({"numAudioFiles":2,"metadata":{"title":"T"}})), ["audio/*"]);
    assert_eq!(types(json!({"numEpisodes":3,"metadata":{"title":"T"}})), ["audio/*"]);
    assert_eq!(types(json!({"ebookFormat":"epub","metadata":{"title":"T"}})), ["application/epub+zip"]);
    assert_eq!(
        types(json!({"numTracks":1,"ebookFormat":"pdf","metadata":{"title":"T"}})),
        ["audio/*", "application/pdf"]
    );
    assert!(types(json!({"metadata":{"title":"T"}})).is_empty(), "nothing held, no viewer");
    // Each of the plugin's two viewers takes one of them.
    let m = Audiobookshelf::default().manifest();
    let accepts = |id: &str| m.viewers.iter().find(|v| v.id == id).map(|v| v.accepts.clone()).unwrap();
    assert!(accepts("play").contains(&"audio/*".into()));
    assert!(
        accepts("read").contains(&"application/epub+zip".into()) && accepts("read").contains(&"application/pdf".into())
    );
}

#[tokio::test]
async fn audiobooks_and_podcasts_end_to_end() {
    use palantarr_sdk::testing::{Answer, Upstream};
    let up = Upstream::start(|asked| {
        if !asked.header("authorization").unwrap_or_default().eq_ignore_ascii_case("bearer tok1") {
            Answer::status(401)
        } else if asked.is("GET", "/api/libraries/lib1/items") {
            Answer::json(json!({"results":[{
                "id":"ab1","mediaType":"book","addedAt":1794700800000_i64,"size":524288000,
                "media":{"duration":36000.0,"metadata":{"title":"Project Hail Mary","authorName":"Andy Weir","narratorName":"Ray Porter","publishedYear":"2021","genres":["Sci-Fi"],"isbn":"9780593135204","asin":"B08G9PRS1K","explicit":true}}
            }]}))
        } else if asked.is("GET", "/api/libraries/lib2/items") {
            Answer::json(json!({"results":[{
                "id":"pod1","mediaType":"podcast","addedAt":1791000000000_i64,"size":104857600,
                "media":{"duration":7200.0,"numEpisodes":24,"metadata":{"title":"Darknet Diaries","author":"Jack Rhysider"}}
            }]}))
        } else if asked.is("GET", "/api/items/pod1") {
            Answer::json(json!({
                "id":"pod1","libraryId":"lib2","mediaType":"podcast","size":104857600,
                "media":{"numEpisodes":24,"metadata":{"title":"Darknet Diaries"}}
            }))
        } else if asked.is("POST", "/api/items/batch/get") {
            assert_eq!(asked.json()["libraryItemIds"], json!(["ab1", "pod1"]));
            Answer::json(json!({"libraryItems":[{
                "id":"pod1","libraryId":"lib2","mediaType":"podcast","size":104857600,
                "media":{"metadata":{"title":"Darknet Diaries"}}
            }]}))
        } else if asked.is("GET", "/api/me") {
            Answer::json(json!({"mediaProgress":[
                {"libraryItemId":"ab1","progress":1.0,"isFinished":true,"finishedAt":1794800000000_i64},
                {"libraryItemId":"pod1","progress":0.4,"isFinished":false,"lastUpdate":1794750000000_i64}
            ]}))
        } else if asked.is("GET", "/api/libraries") {
            Answer::json(json!({"libraries":[
                {"id":"lib1","name":"Audiobooks","mediaType":"book"},
                {"id":"lib2","name":"Podcasts","mediaType":"podcast"}
            ]}))
        } else {
            Answer::status(404)
        }
    })
    .await;
    let url = up.url().to_owned();
    let plugin = Audiobookshelf::default();
    let cfg = Config { url, key: "tok1".into(), public_url: Some("https://abs.example".into()) };
    assert!(plugin.check_upstream(&cfg).await.ok);
    let all = plugin.library(&cfg, LibraryQuery::default()).await.unwrap();
    assert_eq!(all.len(), 2);
    assert!(all.iter().all(|i| i.added_at.is_some()), "when it came in");
    let pods = plugin.library(&cfg, LibraryQuery::of("podcast")).await.unwrap();
    assert_eq!(pods.len(), 1);
    assert_eq!(pods[0].title, "Darknet Diaries");
    let dated = palantarr_sdk::testing::one_dated(&plugin, &cfg, CalendarQuery::month(2026, 11).unwrap()).await;
    assert_eq!(dated.content_rating.and_then(|r| r.min_age), Some(18));
    let ds = plugin.dataset(&cfg, "items").await.unwrap();
    assert_eq!(ds.rows.len(), 2);
    assert_eq!((&ds.rows[0]["runtime"], &ds.rows[0]["author"]), (&json!(600), &json!(["Andy Weir"])));

    // Brokered `discover` and `progress` capabilities.
    let disc = plugin.discover(&cfg, json!({})).await.unwrap();
    let lists = disc["lists"].as_array().unwrap();
    assert_eq!(lists.len(), 1);
    assert_eq!(lists[0]["id"], "recent");
    assert_eq!(lists[0]["items"][0]["title"], "Project Hail Mary");
    assert_eq!(lists[0]["items"][0]["external_ids"]["isbn"], "9780593135204");
    assert_eq!(lists[0]["items"][0]["external_ids"]["asin"], "B08G9PRS1K");
    let shown: palantarr_sdk::DiscoverItem = serde_json::from_value(lists[0]["items"][0].clone()).unwrap();
    assert_eq!(shown.content_rating, plugin.library(&cfg, LibraryQuery::default()).await.unwrap()[0].content_rating);
    assert!(plugin.discover(&cfg, json!({"list": "trending"})).await.unwrap()["lists"].as_array().unwrap().is_empty());
    assert!(matches!(plugin.discover(&cfg, json!({"list": "invalid"})).await, Err(PluginError::BadRequest(_))));

    let w_items = palantarr_sdk::testing::progressed(&plugin, &cfg).await;
    assert_eq!(w_items.len(), 2);
    assert_eq!(w_items[0]["item_id"], "ab1");
    assert_eq!(w_items[0]["finished"], true);
    assert_eq!(w_items[0]["count"], 1);
    assert!(w_items[0]["last_at"].as_str().is_some());
    assert_eq!(w_items[0]["size_bytes"], 524288000);
    assert_eq!(w_items[1]["item_id"], "pod1");
    assert_eq!(w_items[1]["finished"], false);
    assert_eq!(w_items[1]["count"], 0);

    // Those opened: read together, one since removed left out, and no library's items.
    let paths_since = |before: usize| up.asked().into_iter().skip(before).map(|a| a.path).collect::<Vec<_>>();
    let before = up.asked().len();
    let opened = plugin.progress(&cfg, json!({"taken_up": true})).await.unwrap();
    assert_eq!(opened["items"], json!([w_items[1]]));
    assert_eq!(paths_since(before), ["/api/me", "/api/items/batch/get", "/api/libraries"]);

    // Some titles: theirs alone, not every library's items.
    let before = up.asked().len();
    let some = plugin.progress(&cfg, json!({"items": ["pod1", "gone", "not/an/id"]})).await.unwrap();
    let some = some["items"].as_array().unwrap();
    assert_eq!(some.len(), 1, "{some:?}");
    assert_eq!((&some[0]["item_id"], &some[0]["media_type"]), (&json!("pod1"), &json!("podcast")));
    assert_eq!(some[0]["position"], 0.4);
    assert_eq!(paths_since(before), ["/api/me", "/api/items/pod1", "/api/items/gone", "/api/libraries"]);
}

/// Said as none, a title would open at its start, over where they were.
#[tokio::test]
async fn places_that_cant_be_read_are_an_error_not_none() {
    use palantarr_sdk::testing::Upstream;
    let up = Upstream::start(|asked| match asked.path.as_str() {
        "/api/libraries" => one_library(),
        "/api/libraries/lib1/items" => Answer::json(json!({"results":[],"total":0})),
        _ => Answer::status(500),
    })
    .await;
    let (plugin, cfg) = (Audiobookshelf::default(), token_t(up.url()));
    for asked in [json!({}), json!({"taken_up": true}), json!({"items": ["ab1"]})] {
        assert!(plugin.progress(&cfg, asked.clone()).await.is_err(), "{asked}");
    }
}

#[tokio::test]
async fn lists_and_streams_audiobookshelf_assets_over_mock_http() {
    use palantarr_sdk::testing::{Answer, Upstream};
    let up = Upstream::start(|asked| {
        let bytes = |body: &str| Answer::text("application/json", body);
        if asked.is("GET", "/api/items/ab1/file/ino9/download") {
            bytes("AUDIOBYTES")
        } else if asked.is("GET", "/api/items/ab1/cover") {
            bytes("COVERBYTES")
        } else if asked.is("GET", "/api/items/ab1") {
            Answer::json(json!({
                "id": "ab1",
                "mediaType": "book",
                "media": { "metadata": { "title": "Project Hail Mary", "authorName": "Andy Weir" } },
                "libraryFiles": [{
                    "ino": "ino9",
                    "fileType": "audio",
                    "metadata": { "filename": "Project Hail Mary.m4b", "size": 4096 }
                }]
            }))
        } else {
            bytes("{}").with_status(404)
        }
    })
    .await;
    let url = up.url().to_owned();
    let plugin = Audiobookshelf::default();
    let cfg = token_t(&url);
    let res = plugin.assets(&cfg, "audiobook", "ab1").await.unwrap();
    assert_eq!(res.assets.len(), 3);
    assert_eq!(res.assets[0].role, AssetRole::Primary);
    assert_eq!(res.assets[0].filename, "Project Hail Mary.m4b");
    assert_eq!(res.assets[1].role, AssetRole::Artwork);
    assert_eq!(res.assets[2].role, AssetRole::Metadata);

    assert_eq!(palantarr_sdk::testing::asset_bytes(&plugin, &cfg, &res.assets[0].id).await, b"AUDIOBYTES");
    assert_eq!(palantarr_sdk::testing::asset_bytes(&plugin, &cfg, &res.assets[1].id).await, b"COVERBYTES");
    assert!(
        String::from_utf8_lossy(&palantarr_sdk::testing::asset_bytes(&plugin, &cfg, &res.assets[2].id).await)
            .contains("Andy Weir")
    );
}

#[tokio::test]
async fn an_items_cover_is_streamed_through_the_plugin_with_its_token() {
    use palantarr_sdk::testing::{Answer, Upstream};
    let up = Upstream::start(|asked| {
        if !asked.header("authorization").unwrap_or_default().eq_ignore_ascii_case("bearer t") {
            Answer::status(401)
        } else if asked.is("GET", "/api/items/ab1/cover") {
            Answer::text("image/webp", "COVER").with_header("cache-control", "max-age=60")
        } else if asked.is("GET", "/api/libraries/lib1/items") {
            Answer::json(json!({"results":[{"id":"ab1","mediaType":"book","media":{"metadata":{"title":"T"}}}]}))
        } else if asked.is("GET", "/api/libraries") {
            one_library()
        } else {
            Answer::status(404)
        }
    })
    .await;
    let plugin = Audiobookshelf::default();
    let cfg = token_t(up.url());
    let items = plugin.library(&cfg, LibraryQuery::default()).await.unwrap();
    assert_eq!(items[0].image.as_deref(), Some("plugin-image:item/ab1"));

    let img = plugin.image(&cfg, "item/ab1", ImageSize::Card).await.unwrap().unwrap();
    assert_eq!((img.content_type.as_str(), img.body.as_slice()), ("image/webp", b"COVER".as_slice()));
    assert_eq!(img.cache_control.as_deref(), Some("max-age=60"));
    assert!(plugin.image(&cfg, "item/ab2", ImageSize::Card).await.unwrap().is_none(), "none upstream");
    assert!(plugin.image(&cfg, "item/../ab1", ImageSize::Card).await.unwrap().is_none());
    assert!(plugin.image(&cfg, "file/ab1", ImageSize::Card).await.unwrap().is_none());
}

/// The policies go by what `lookup` says of a title asked for by its id.
#[tokio::test]
async fn an_item_looked_up_is_as_the_library_has_it_its_age_rating_too() {
    use palantarr_sdk::testing::Upstream;
    let item = || {
        json!({"id":"li1","libraryId":"lib1","mediaType":"book","addedAt":1_794_960_000_000_i64,
            "media":{"numTracks":1,"metadata":{"title":"Night Harbour","explicit":true}}})
    };
    let up = Upstream::start(move |asked| match asked.path.as_str() {
        "/api/libraries" => one_library(),
        "/api/libraries/lib1/items" => Answer::json(json!({"results":[item()],"total":1})),
        "/api/items/li1" => Answer::json(item()),
        "/api/items/broken" => Answer::status(500),
        _ => Answer::status(404),
    })
    .await;
    let (plugin, cfg) = (Audiobookshelf::default(), token_t(up.url()));
    let held = plugin.library(&cfg, LibraryQuery::default()).await.unwrap().remove(0);
    assert_eq!(held.content_rating.as_ref().and_then(|r| r.min_age), Some(18));
    assert_eq!(plugin.item(&cfg, "audiobook", "li1").await.unwrap(), Some(held.clone()));
    for none in ["other", "not/an/id"] {
        assert_eq!(plugin.item(&cfg, "audiobook", none).await.unwrap(), None, "{none}");
    }
    assert!(plugin.item(&cfg, "audiobook", "broken").await.is_err(), "unsure isn't unrated");
    assert!(plugin.manifest().offers(service::LOOKUP));
}
