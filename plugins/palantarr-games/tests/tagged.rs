//! A game's platform as its file is said to be, and as a person corrects it.
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use palantarr_manager::file_tags::{Corrected, correct};
use palantarr_manager::{Keeper, Manager, Scans};
use palantarr_plugin_palantarr_games::{GameRecord, Games, GamesConfig};
use palantarr_sdk::http::Method::{Get, Post};
use palantarr_sdk::testing::{FakeServer, TempDir};
use palantarr_sdk::{
    BrokerAnswer, BrokerResponse, FileTag, FileTags, FileTagsRequest, LibraryQuery, SearchQuery, TaggedFile, file_tag,
    service,
};
use serde_json::{Value, json};

/// Has `server` say every file is for `platform`, `confidence` sure.
fn saying(server: &FakeServer, platform: &'static str, confidence: u8) {
    server.answer_broker(move |asked| {
        if asked.capability != service::FILE_TAGS {
            return Ok(BrokerResponse::default());
        }
        let asked: FileTagsRequest = serde_json::from_value(asked.payload.clone()).unwrap();
        let tags = vec![FileTag::new("platform", platform, confidence, "it says so")];
        let files = asked.files.into_iter().map(|f| TaggedFile { key: f.key, tags: tags.clone(), unread: None });
        let payload = serde_json::to_value(FileTags { files: files.collect() }).unwrap();
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "says".into(), payload }], failures: vec![] })
    });
}

/// Each game kept: its title and its platform.
async fn kept(games: &Games) -> Vec<(String, String)> {
    let mut kept: Vec<_> = games.games.list().await.unwrap().into_iter().map(|g| (g.about.title, g.platform)).collect();
    kept.sort();
    kept
}

#[tokio::test]
async fn a_games_platform_is_its_files_over_its_folders_and_a_persons_over_both() {
    let server = FakeServer::start().await;
    let task = async {
        let dir = TempDir::new("games-tagged");
        for file in ["ps1/Star Hopper.chd", "Moon Digger.chd", "bios/startup.bin"] {
            let at = dir.path().join(file);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, file).unwrap();
        }
        let cfg = GamesConfig { library_root: dir.path().to_string_lossy().into_owned(), ..GamesConfig::default() };
        let games = Games::default();
        let on =
            |a: &str, b: &str| [("Moon Digger".to_owned(), a.to_owned()), ("Star Hopper".to_owned(), b.to_owned())];

        // No plugin to say: its folder, and none is no platform's.
        games.scan_library_with(&cfg).await.unwrap();
        assert_eq!(kept(&games).await, on("", "ps1")[1..]);

        saying(&server, "saturn", file_tag::READ - 1);
        games.scan_library_with(&cfg).await.unwrap();
        assert_eq!(kept(&games).await, on("", "saturn")[1..], "no game by its extension alone");

        // The file changed, so it's asked about again.
        saying(&server, "saturn", file_tag::READ);
        for file in ["ps1/Star Hopper.chd", "Moon Digger.chd"] {
            std::fs::write(dir.path().join(file), format!("{file}, again")).unwrap();
        }
        games.scan_library_with(&cfg).await.unwrap();
        assert_eq!(kept(&games).await, on("saturn", "saturn"));

        let game = games.games.list().await.unwrap().into_iter().find(|g| g.about.title == "Star Hopper").unwrap();
        let path = game.file_path.clone().unwrap();
        let asked = Corrected { id: game.id.clone(), path: path.clone(), tags: vec!["platform:dreamcast".into()] };
        correct(dir.path(), &asked).await.unwrap();
        games.retagged(&cfg, &game.id, &path).await.unwrap();
        assert_eq!(kept(&games).await, on("saturn", "dreamcast"), "at once");
        games.scan_library_with(&cfg).await.unwrap();
        assert_eq!(kept(&games).await, on("saturn", "dreamcast"), "through a scan");
        assert!(games.games.get(&game.id).await.unwrap().is_some(), "its id as it was");
    };
    server.within(task).await;
}

#[test]
fn a_game_file_is_tagged_from_where_its_kept_and_firmware_and_other_files_are_not() {
    let cfg = GamesConfig::default();
    for (rel, filed) in [
        ("ps1/Star Hopper.chd", Some(vec!["platform:ps1"])),
        ("psx/Star Hopper.chd", Some(vec!["platform:ps1"])),
        ("discs/Star Hopper.chd", Some(vec![])),
        ("Star Hopper.chd", Some(vec![])),
        ("bios/startup.bin", None),
        ("Firmware/startup.bin", None),
        ("discs/cover.png", None),
        ("discs/readme.md", None),
    ] {
        let got = Games::filed(&cfg, std::path::Path::new(rel));
        assert_eq!(got, filed.map(|tags| tags.into_iter().map(str::to_owned).collect()), "{rel}");
    }
}

/// A game kept at `path`, on the PlayStation's platform.
async fn keep(games: &Games, path: &str) {
    let mut game =
        GameRecord { id: "hopper".into(), platform: "ps1".into(), status: "owned".into(), ..Default::default() };
    game.about.title = "Star Hopper".into();
    game.file_path = Some(path.into());
    games.games.put(&game).await.unwrap();
}

#[tokio::test]
async fn what_a_games_files_are_is_read_and_corrected_by_someone_who_manages_plugins() {
    let server = FakeServer::start().await;
    let games = Games::default();
    server.within(keep(&games, "ps1/Star Hopper.chd")).await;
    let served = server.serve(games).await;
    let manage = Some("manage_plugins");
    let word = json!({ "id": "hopper", "path": "ps1/Star Hopper.chd", "tags": ["platform:saturn"] });

    for permissions in [None, Some("browse,request")] {
        assert_eq!(served.call(Get, "/v1/app/file-tags?id=hopper", permissions, None).await.status(), 403);
        assert_eq!(served.call(Post, "/v1/app/file-tags", permissions, Some(&word)).await.status(), 403);
    }

    // Not scanned yet: nothing said of it, and what may be corrected.
    let r = served.call(Get, "/v1/app/file-tags?id=hopper", manage, None).await;
    assert_eq!(r.status(), 200, "{}", r.text());
    let said: Value = r.json().unwrap();
    assert_eq!((&said["files"][0]["path"], &said["files"][0]["asked"]), (&json!("ps1/Star Hopper.chd"), &json!(false)));
    let options = said["fields"][0]["options"].as_array().unwrap();
    assert_eq!(said["fields"][0]["id"], "platform");
    assert!(options.iter().any(|o| o["value"] == "saturn"), "{options:?}");

    let r = served.call(Get, "/v1/app/file-tags?id=another", manage, None).await;
    assert_eq!(r.status(), 422, "no such title: {}", r.text());
    // A file that isn't its own, and no payload.
    let others = json!({ "id": "hopper", "path": "../elsewhere.chd", "tags": ["platform:saturn"] });
    for body in [Some(&others), None] {
        let r = served.call(Post, "/v1/app/file-tags", manage, body).await;
        assert_eq!(r.status(), 422, "{body:?}: {}", r.text());
    }
}

#[tokio::test]
async fn a_persons_correction_is_kept_said_and_taken_back() {
    FakeServer::serving(async {
        let dir = TempDir::new("games-corrected");
        let path = "ps1/Star Hopper.chd";
        std::fs::create_dir_all(dir.path().join("ps1")).unwrap();
        std::fs::write(dir.path().join(path), b"a disc").unwrap();
        let cfg = GamesConfig { library_root: dir.path().to_string_lossy().into_owned(), ..GamesConfig::default() };
        let games = Games::default();
        keep(&games, path).await;
        let say = |tags: &[&str]| Some(json!({ "id": "hopper", "path": path, "tags": tags }));

        let done = games.correct_file(&cfg, say(&["platform:saturn"])).await.unwrap();
        assert_eq!(done, json!({ "tags": ["platform:saturn"], "message": format!("{path} is platform:saturn") }));
        assert_eq!(kept(&games).await, [("Star Hopper".to_owned(), "saturn".to_owned())]);
        let shelved = games.library_with(&cfg, LibraryQuery::default()).await.unwrap().remove(0);
        assert!(shelved.asset_types.contains(&"platform:saturn".to_owned()), "{:?}", shelved.asset_types);
        let found = games.search_with(&cfg, &SearchQuery::new("hopper")).await.unwrap().remove(0).item;
        assert_eq!(found.asset_types, shelved.asset_types, "found, it opens as it does in the library");
        let said = games.files_said(&cfg, "hopper").await.unwrap();
        assert_eq!(said["files"][0]["corrected"], json!(["platform:saturn"]));

        let why = games.correct_file(&cfg, say(&["saturn"])).await.unwrap_err();
        assert!(why.to_string().contains("isn't a tag"), "{why}");

        let done = games.correct_file(&cfg, say(&[])).await.unwrap();
        assert_eq!(done["message"], format!("{path} goes by its folder and name"));
        assert_eq!(kept(&games).await, [("Star Hopper".to_owned(), "ps1".to_owned())], "its folder's again");
    })
    .await;
}

#[tokio::test]
async fn a_games_copies_are_listed_and_chosen_by_someone_who_manages_plugins() {
    let server = FakeServer::start().await;
    let games = Games::default();
    server.within(keep(&games, "ps1/Star Hopper.chd")).await;
    let served = server.serve(games).await;
    let word = json!({ "id": "hopper", "path": "ps1/Star Hopper.chd" });
    for permissions in [None, Some("browse,request")] {
        assert_eq!(served.call(Get, "/v1/app/copies?id=hopper", permissions, None).await.status(), 403);
        assert_eq!(served.call(Post, "/v1/app/copies", permissions, Some(&word)).await.status(), 403);
    }
    let manage = Some("manage_plugins");
    let r = served.call(Get, "/v1/app/copies?id=hopper", manage, None).await;
    assert_eq!((r.status(), r.json::<Value>().unwrap()), (200, json!({ "copies": [] })));
    // The one it opens is no other copy; no payload.
    for body in [Some(&word), None] {
        let r = served.call(Post, "/v1/app/copies", manage, body).await;
        assert_eq!(r.status(), 422, "{body:?}: {}", r.text());
    }
}
