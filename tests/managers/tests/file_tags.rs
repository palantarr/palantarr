//! What a file is, said by one plugin and gone by in another, through a
//! real server: Games' library scanned with Fingerprinter running, by each
//! file's own header, then as a person corrects it. (A test file of its
//! own: the plugins' settings come from the environment.)
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use palantarr_plugin_palantarr_fingerprinter::Fingerprinter;
use palantarr_plugin_palantarr_games::Games;
use palantarr_plugin_palantarr_quality::Quality;
use palantarr_sdk::{env_name, testing::TempDir};
use palantarr_stack_tests::{Server, requests::Ui};
use serde_json::{Value, json};

const ADA: &str = "ada@example.com";
const GAMES: &str = "plugins/palantarr-games";

/// Scans the library, and waits for it: each game's title, platform and id.
async fn scanned(ui: &Ui) -> Vec<(String, String, String)> {
    let (status, ran) = ui.post("jobs/palantarr-games/scan/run", ADA, json!({})).await;
    assert_eq!((status, &ran["ok"]), (200, &json!(true)), "{ran}");
    let (_, library) = ui.get("library/page?limit=500", ADA).await;
    let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    let mut games: Vec<_> = library["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| (text(&g["title"]), text(&g["fields"]["platform"]), text(&g["id"])))
        .collect();
    games.sort();
    games
}

#[tokio::test]
async fn a_game_is_on_the_platform_its_header_says_until_a_person_says_another() {
    let media = TempDir::new("file-tags");
    let library = media.path().join("games");
    // Headers and nothing more: no game.
    let nes = |fill: u8| [b"NES\x1A".as_slice(), &[1, 1], &[0; 10], &[fill; 24 * 1024]].concat();
    for (file, bytes) in [
        ("ps1/Moon Digger.bin", nes(1)),
        ("Star Hopper.nes", nes(2)),
        // Its extension alone says a platform, its header none.
        ("Hollow.gba", b"no header".to_vec()),
    ] {
        let at = library.join(file);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, bytes).unwrap();
    }
    // SAFETY: set before any plugin (their only readers) starts.
    unsafe {
        std::env::set_var(env_name("palantarr-fingerprinter", "mediaRoot"), media.path());
        std::env::set_var(env_name("palantarr-games", "libraryRoot"), &library);
        std::env::set_var(env_name("palantarr-games", "downloadsRoot"), media.path().join("downloads"));
        std::env::set_var(env_name("palantarr-games", "recycleDir"), media.path().join("recycle"));
    }
    let s = Server::start(None, true).await;
    s.run(Quality).await;
    s.run(Games::default()).await;
    let ui = Ui(s.ui.clone());
    assert_eq!(ui.get("me", ADA).await.0, 200);
    let on = |games: &[(String, String, String)]| -> Vec<(String, String)> {
        games.iter().map(|(title, platform, _)| (title.clone(), platform.clone())).collect()
    };
    let is = |title: &str, platform: &str| (title.to_owned(), platform.to_owned());

    // Nothing to say what a file is: a platform's folder does.
    assert_eq!(on(&scanned(&ui).await), [is("Moon Digger", "ps1")]);

    s.run(Fingerprinter).await;
    let found = scanned(&ui).await;
    assert_eq!(on(&found), [is("Moon Digger", "nes"), is("Star Hopper", "nes")]);

    // Said to be the wrong one, by a person.
    let id = &found[0].2;
    let (status, said) = ui.get(&format!("{GAMES}/app/file-tags?id={id}"), ADA).await;
    assert_eq!(status, 200, "{said}");
    assert_eq!(said["files"][0]["tags"], json!(["format:nes", "platform:nes"]));
    let word = json!({ "id": id, "path": said["files"][0]["path"], "tags": ["platform:snes"] });
    let (status, done) = ui.post(&format!("{GAMES}/app/file-tags"), ADA, word).await;
    assert_eq!(status, 200, "{done}");
    let (_, said) = ui.get(&format!("{GAMES}/app/file-tags?id={id}"), ADA).await;
    assert_eq!(said["files"][0]["corrected"], json!(["platform:snes"]), "{said}");
    assert_eq!(on(&scanned(&ui).await), [is("Moon Digger", "snes"), is("Star Hopper", "nes")], "through a scan");
}
