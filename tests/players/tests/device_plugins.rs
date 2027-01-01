//! A device plays what its server has with the player it takes from that
//! server: two real servers, each with its plugin host, the players' own
//! components. Needs `--features plugin-host`.

#![cfg(feature = "plugin-host")]
#![allow(clippy::unwrap_used)]

use std::path::Path;

use palantarr_sdk::testing::TempDir;
use palantarr_stack_tests::{components::component, devices::Running};
use reqwest::{Client, StatusCode};
use serde_json::{Value, json};

/// The one player these tests run as a component.
const EMULATOR: &str = "emulatorjs-integration";

/// A server at `dir` with the emulator.
async fn server(dir: &Path) -> Running {
    Running::server(dir, &[(EMULATOR, component(&[EMULATOR], EMULATOR))]).await
}

/// The emulator, its screen and what it runs a game with, are the device's
/// own: a game opens with the server away, and what's saved then goes there.
#[tokio::test]
async fn an_emulator_runs_offline_and_a_save_made_there_reaches_the_server() {
    const APP: &str = "plugins/emulatorjs-integration/app/sram";
    let tmp = TempDir::new("copy-emulator");
    let its = tmp.path().join("there");
    let there = server(&its).await;
    let save = async |at: &Running, game: &str, data: &str| {
        let r = Client::new().post(format!("{}/api/v1/{APP}/{game}", at.ui)).json(&json!({ "data": data }));
        let r = r.send().await.unwrap();
        assert_eq!(r.status(), StatusCode::OK, "{}", r.text().await.unwrap());
    };
    save(&there, "games:before", "AA==").await;
    let here = Running::device(&tmp.path().join("here"), &there.ui).await;
    assert_eq!(here.ids().await, ["emulatorjs-integration"]);
    here.pass().await;

    let server = there.ui.clone();
    there.stop().await;
    let shown = here.get("contributions").await;
    assert_eq!(shown["viewers"][0]["plugin"], "emulatorjs-integration", "{shown}");
    for file in ["emulator.js", "keep.js", "data/emulator.min.js"] {
        let r = reqwest::get(format!("{}/api/v1/plugins/emulatorjs-integration/ui/{file}", here.ui)).await.unwrap();
        assert_eq!(r.status(), StatusCode::OK, "{file}");
        assert!(!r.bytes().await.unwrap().is_empty(), "{file}");
    }
    assert_eq!(here.get(&format!("{APP}/games:before")).await["data"], "AA==", "saved there before");
    save(&here, "games:offline", "AQ==").await;

    let there = Running::again(&its, &server).await;
    here.pass().await;
    assert_eq!(there.get(&format!("{APP}/games:offline")).await["data"], "AQ==");
}

/// A game played in the browser goes on in another program on a device, and
/// back: its save there is a file, by the device's own plugin.
#[tokio::test]
async fn a_save_goes_between_the_servers_browser_and_a_program_on_a_device() {
    const PLUGIN: &str = "plugins/emulatorjs-integration";
    const FILE: &str = "Orbit (World).srm";
    let (tmp, saves) = (TempDir::new("save-files"), TempDir::new("save-files-out"));
    let there = server(&tmp.path().join("there")).await;
    let sent = async |at: &Running, method: reqwest::Method, path: &str, body: Value| {
        let r = Client::new().request(method, format!("{}/api/v1/{path}", at.ui)).json(&body).send().await.unwrap();
        assert!(r.status().is_success(), "{path}: {}", r.text().await.unwrap());
    };
    let game = format!("{PLUGIN}/app/sram/games:g1");
    let save = |data: &str| json!({ "data": data, "title": "Orbit", "file": "Orbit (World).gb" });
    sent(&there, reqwest::Method::POST, &game, save("AQ==")).await;

    let here = Running::device(&tmp.path().join("here"), &there.ui).await;
    here.pass().await;
    let folder = json!({ "values": { "saves_folder": saves.path() } });
    sent(&here, reqwest::Method::PUT, &format!("{PLUGIN}/settings"), folder).await;
    let file = saves.path().join(FILE);
    // Opened there once; the plugin may be starting again with its folder.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while !file.exists() && std::time::Instant::now() < deadline {
        let _ =
            Client::new().get(format!("{}/api/v1/{game}?title=Orbit&file=Orbit%20(World).gb", here.ui)).send().await;
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
    assert_eq!(std::fs::read(&file).unwrap(), [1], "the server's save, a file on the device");

    std::fs::write(&file, [2]).unwrap();
    assert_eq!(here.get(&format!("{game}?title=Orbit&file=Orbit%20(World).gb")).await["data"], "Ag==");
    here.pass().await;
    assert_eq!(there.get(&game).await["data"], "Ag==", "the program's save, on the server");
}
