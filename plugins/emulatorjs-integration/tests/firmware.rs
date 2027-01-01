//! A console's own firmware, from a real folder: what a game is given, why
//! one can't open, and that nothing else in it, or out of it, is read.
#![cfg(not(target_arch = "wasm32"))]
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::{collections::BTreeMap, fs};

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use palantarr_file_ops::testing::Unreadable;
use palantarr_plugin_emulatorjs_integration::{
    ID,
    firmware::{FOLDER, call, check, setting},
};
use palantarr_sdk::{AppRequest, Resolved, testing::TempDir};
use serde_json::json;

fn set(folder: Option<&TempDir>) -> Resolved {
    let stored = folder.map(|f| (FOLDER.to_owned(), json!(f.path()))).into_iter().collect();
    Resolved::resolve(ID, &[setting()], &stored, |_| None)
}

fn types(all: &[&str]) -> Vec<String> {
    all.iter().map(|t| (*t).to_owned()).collect()
}

fn get(from: Option<&str>) -> AppRequest {
    let query: BTreeMap<_, _> = from.map(|f| ("from".to_owned(), f.to_owned())).into_iter().collect();
    AppRequest { method: "GET".into(), path: String::new(), query, body: None }
}

#[tokio::test]
async fn only_a_game_whose_console_needs_its_firmware_waits_for_it() {
    let (coleco, gb) = (types(&["platform:colecovision"]), types(&["platform:gb"]));
    let none = set(None);
    let said = check(&coleco, &none).await;
    assert!(!said.ok);
    assert!(said.message.contains("colecovision.rom") && said.message.contains("no System folder"), "{}", said.message);
    assert!(check(&gb, &none).await.ok);
    assert!(check(&types(&["platform:elsewhere"]), &none).await.ok, "not ours to refuse");
    assert!(check(&[], &none).await.ok, "nothing's wrong with setting none");

    let dir = TempDir::new("system-folder");
    let folder = set(Some(&dir));
    let said = check(&coleco, &folder).await;
    assert!(!said.ok && !said.message.contains(&dir.path().display().to_string()), "{}", said.message);
    fs::write(dir.path().join("colecovision.rom"), b"mine").unwrap();
    assert!(check(&coleco, &folder).await.ok);
    assert_eq!(check(&[], &folder).await.message, "Firmware for: ColecoVision");

    // Any one of a system's will do; a console that has a stand-in needs none.
    assert!(!check(&types(&["platform:3do"]), &folder).await.ok);
    fs::write(dir.path().join("goldstar.bin"), b"mine").unwrap();
    assert!(check(&types(&["platform:3do"]), &folder).await.ok);
    assert!(check(&types(&["platform:ps1"]), &folder).await.ok);
    // One only some of its games need is asked of those, as they're opened.
    assert!(check(&types(&["platform:nes"]), &folder).await.ok);

    fs::remove_dir_all(dir.path()).unwrap();
    assert!(!check(&[], &folder).await.ok, "a folder that's gone is said");
}

#[tokio::test]
async fn firmware_thats_there_and_cant_be_read_isnt_said_to_be_missing() {
    let dir = TempDir::new("system-folder");
    let at = dir.path().join("colecovision.rom");
    fs::write(&at, b"mine").unwrap();
    let held = Unreadable::file(&at);
    if fs::File::open(&at).is_ok() {
        return; // as root, anything can be read
    }
    let folder = set(Some(&dir));
    let said = check(&types(&["platform:colecovision"]), &folder).await;
    assert!(!said.ok && said.message.contains("can't be read"), "{}", said.message);
    assert!(!said.message.contains("it isn't in"), "{}", said.message);
    let part = call("coleco/colecovision.rom", &get(None), &folder).await.unwrap_err().to_string();
    assert!(!part.contains("any more"), "{part}");
    drop(held);
    assert!(check(&types(&["platform:colecovision"]), &folder).await.ok);
}

#[tokio::test]
async fn a_file_a_core_looks_for_is_read_in_parts_and_nothing_else_is() {
    let dir = TempDir::new("system-folder");
    let folder = set(Some(&dir));
    let bytes: Vec<u8> = (0..800 * 1024_u32).map(|n| (n % 251) as u8).collect();
    fs::write(dir.path().join("pcfx.rom"), &bytes).unwrap();
    fs::write(dir.path().join("secret.txt"), b"secret").unwrap();

    let mut got = Vec::new();
    while got.len() < bytes.len() {
        let part = call("pcfx/pcfx.rom", &get(Some(&got.len().to_string())), &folder).await.unwrap();
        assert_eq!(part["size"], bytes.len());
        got.extend(BASE64.decode(part["data"].as_str().unwrap()).unwrap());
    }
    assert!(got == bytes);

    for path in
        ["pcfx/secret.txt", "pcfx/../pcfx.rom", "gb/pcfx.rom", "coleco/pcfx.rom", "nowhere/pcfx.rom", "pcfx", ""]
    {
        assert!(call(path, &get(None), &folder).await.is_err(), "{path}");
    }
    let mut post = get(None);
    post.method = "POST".into();
    assert!(call("pcfx/pcfx.rom", &post, &folder).await.is_err());
    let gone = call("coleco/colecovision.rom", &get(None), &folder).await.unwrap_err().to_string();
    assert!(gone.contains("colecovision.rom") && !gone.contains("system-folder"), "{gone}");
}

#[cfg(unix)]
#[tokio::test]
async fn a_link_out_of_the_folder_is_not_followed() {
    let (dir, elsewhere) = (TempDir::new("system-folder"), TempDir::new("elsewhere"));
    fs::write(elsewhere.path().join("pcfx.rom"), b"theirs").unwrap();
    std::os::unix::fs::symlink(elsewhere.path().join("pcfx.rom"), dir.path().join("pcfx.rom")).unwrap();
    let folder = set(Some(&dir));
    assert!(call("pcfx/pcfx.rom", &get(None), &folder).await.is_err());
    assert!(!check(&types(&["platform:pcfx"]), &folder).await.ok);
}

/// A share that hangs: opening a game waits no longer for it than it must.
#[tokio::test]
async fn a_folder_that_doesnt_answer_is_said_at_once_once_its_known() {
    let dir = TempDir::new("system-folder");
    let folder = set(Some(&dir));
    let _hung = palantarr_sdk::testing::Hung::at(dir.path()).await;
    let said = check(&types(&["platform:colecovision"]), &folder).await;
    assert!(!said.ok && said.message.contains("isn't answering"), "{}", said.message);
    assert!(check(&types(&["platform:ps1"]), &folder).await.ok, "one that plays without does");
    let read = call("coleco/colecovision.rom", &get(None), &folder).await.unwrap_err().to_string();
    assert!(read.contains("isn't answering") && !read.contains("system-folder"), "{read}");
}
