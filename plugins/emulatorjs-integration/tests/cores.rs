//! A core, through its app and its screen's files,
//! as the server calls them: fetched when asked for, and served as a ZIP.
#![cfg(not(target_arch = "wasm32"))]
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::io::{Cursor, Read as _};

use palantarr_plugin_emulatorjs_integration::EmulatorJs;
use palantarr_sdk::{
    GRANT_HEADER, KEY_HEADER, USER_HEADER, USER_PERMISSIONS_HEADER, http,
    runtime::{Plugin as _, Served},
    testing::FakeServer,
};

const CORE: &str = "cores/snes9x-wasm.data";

async fn plugin() -> (FakeServer, String, Served) {
    let server = FakeServer::start().await;
    let bound = palantarr_sdk::runtime::bind().await.unwrap();
    let url = bound.url.clone();
    let served = bound.serve(EmulatorJs, server.url(), None);
    served.host.register().await.unwrap();
    (server, url, served)
}

async fn call(plugin: &str, method: &str, path: &str) -> http::Response {
    let (client, url) = (http::Client::new(), format!("{plugin}/v1/{path}"));
    let req = if method == "POST" { client.post(url) } else { client.get(url) };
    let req = req.header(KEY_HEADER, "fake-key").header(USER_HEADER, "ann").header(GRANT_HEADER, "ann");
    req.header(USER_PERMISSIONS_HEADER, "browse").send().await.unwrap()
}

fn archive(name: &str, bytes: &[u8]) -> Vec<u8> {
    let mut packed = sevenz_rust2::ArchiveWriter::new(Cursor::new(vec![])).unwrap();
    packed.push_archive_entry(sevenz_rust2::ArchiveEntry::new_file(name), Some(bytes)).unwrap();
    packed.finish().unwrap().into_inner()
}

#[tokio::test]
async fn a_core_is_fetched_when_a_game_needs_it_and_served_as_a_zip() {
    let (server, plugin, _served) = plugin().await;
    server.set_file("cores", CORE, &archive("snes9x_libretro.wasm", b"the core"));
    let (state, file) = (format!("app/core/{CORE}"), format!("ui/data/{CORE}"));

    assert_eq!(call(&plugin, "GET", &file).await.status(), 404, "not fetched yet");
    let before: serde_json::Value = call(&plugin, "GET", &state).await.json().unwrap();
    assert_eq!((&before["held"], &before["fetching"]), (&false.into(), &false.into()));
    let asked: serde_json::Value = call(&plugin, "POST", &state).await.json().unwrap();
    assert_eq!(asked["fetching"], true);

    server.set_file_arrives("cores", CORE, None);
    let served = call(&plugin, "GET", &file).await;
    assert_eq!(served.status(), 200);
    let tag = served.header("etag").unwrap().to_owned();
    let mut zip = zip::ZipArchive::new(Cursor::new(served.into_bytes())).unwrap();
    let mut core = String::new();
    zip.by_name("snes9x_libretro.wasm").unwrap().read_to_string(&mut core).unwrap();
    assert_eq!(core, "the core");

    // One the browser kept is told so by its pinned digest: here another
    // core was last, so it would be unpacked again to be tagged by its bytes.
    let other = "cores/mgba-wasm.data";
    server.set_file("cores", other, &archive("mgba_libretro.wasm", b"another"));
    server.set_file_arrives("cores", other, None);
    assert_eq!(call(&plugin, "GET", &format!("ui/data/{other}")).await.status(), 200);
    server.set_file("cores", CORE, b"7z\xBC\xAF\x27\x1Cbroken");
    server.set_file_arrives("cores", CORE, None);
    let kept = http::Client::new().get(format!("{plugin}/v1/{file}")).header(KEY_HEADER, "fake-key");
    let kept = kept.header(USER_HEADER, "ann").header(GRANT_HEADER, "ann").header(USER_PERMISSIONS_HEADER, "browse");
    assert_eq!(kept.header("if-none-match", &tag).send().await.unwrap().status(), 304);

    // Revoked, it's served no longer, though it was a moment ago.
    server.refuse_file_sets(true);
    let refused = call(&plugin, "GET", &file).await;
    assert_eq!(refused.status(), 403, "{}", refused.text());
    assert_eq!(call(&plugin, "GET", &state).await.status(), 403);
}

#[tokio::test]
async fn only_a_core_it_declares_is_asked_for() {
    let (_server, plugin, _served) = plugin().await;
    for path in ["cores/none-wasm.data", "cores/../secret", "other.js"] {
        assert_eq!(call(&plugin, "GET", &format!("ui/data/{path}")).await.status(), 404, "{path}");
    }
    assert!(EmulatorJs.manifest().file_sets[0].file(CORE).is_some());
}
