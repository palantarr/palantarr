//! A device that keeps a copy of its server takes the plugins for devices
//! from that server and runs them itself: two real servers, each with its
//! plugin host, the plugins' own components. Needs `--features plugin-host`.

#![cfg(feature = "plugin-host")]
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use palantarr_sdk::testing::TempDir;
use palantarr_server::signing::SignaturePolicy;
use palantarr_stack_tests::{
    components::component,
    devices::{ANYWHERE, Running},
};
use reqwest::{Client, StatusCode};
use serde_json::{Value, json};

/// The plugins these tests run as components.
const COMPONENTS: &[&str] = &["library", "search", "demo-books", "greedy", "device-sync"];

fn modules<'a>(plugins: &[&'a str]) -> Vec<(&'a str, PathBuf)> {
    plugins.iter().map(|p| (*p, component(COMPONENTS, p))).collect()
}

/// `plugin`'s component with a section of no meaning added: another module,
/// the same plugin.
fn changed(plugin: &str, dir: &Path) -> std::path::PathBuf {
    let mut bytes = std::fs::read(component(COMPONENTS, plugin)).unwrap();
    // A custom section (id 0) of 5 bytes: its name's length, "next".
    bytes.extend_from_slice(&[0, 5, 4, b'n', b'e', b'x', b't']);
    let at = dir.join(format!("{plugin}-next.wasm"));
    std::fs::write(&at, bytes).unwrap();
    at
}

#[tokio::test]
async fn a_copy_installs_its_servers_plugins() {
    let tmp = TempDir::new("copy-installs");
    let there = Running::server(&tmp.path().join("there"), &modules(&["library", "search", "demo-books"])).await;
    let here = Running::device(&tmp.path().join("here"), &there.ui).await;

    // Those for devices, as they are there; the others stay there.
    let theirs = there.hosted().await;
    let expected: Vec<_> = theirs
        .into_iter()
        .filter(|(id, ..)| id != "demo-books")
        .map(|(id, sha, _)| (id, sha, "followed".to_owned()))
        .collect();
    assert_eq!(here.hosted().await, expected);
    let taken = here.taken().await;
    assert_eq!(taken["problem"], Value::Null, "{taken}");
    let said: Vec<_> =
        taken["items"].as_array().unwrap().iter().map(|p| (&p["name"], &p["running"], &p["progress"])).collect();
    assert_eq!(said, [(&json!("Library"), &json!(true), &Value::Null), (&json!("Search"), &json!(true), &Value::Null)]);

    // The server's to give, not the app's to change; the user's own wins.
    let r = Client::new().delete(format!("{}/api/v1/host/plugins/library", here.ui)).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::CONFLICT);
    assert!(r.text().await.unwrap().contains("keeps a copy of"));
    let own = changed("library", tmp.path());
    here.install("library", &own).await;
    let mine = here.hosted().await[0].clone();
    assert_eq!((mine.0.as_str(), mine.2.as_str()), ("library", "ui"));
    here.pass().await;
    assert_eq!(here.hosted().await[0], mine, "never replaced by the server's");
}

#[tokio::test]
async fn a_copy_works_offline_with_no_registry() {
    let tmp = TempDir::new("copy-offline");
    let there = Running::server(&tmp.path().join("there"), &modules(&["library", "demo-books"])).await;
    let (server, dir) = (there.ui.clone(), tmp.path().join("here"));
    let here = Running::device(&dir, &server).await;
    there.stop().await;
    here.stop().await;

    // Started again with its server away: its own library screen, its
    // module and guides, and the server's items as last seen.
    let here = Running::device(&dir, &server).await;
    assert_eq!(here.ids().await, ["library"]);
    let shown = here.get("contributions").await;
    assert!(shown["views"].as_array().unwrap().iter().any(|v| v["plugin"] == "library"), "{}", shown["views"]);
    for file in ["ui/library.js", "docs/README.md"] {
        let r = reqwest::get(format!("{}/api/v1/plugins/library/{file}", here.ui)).await.unwrap();
        assert_eq!(r.status(), StatusCode::OK, "{file}");
    }
    let page = here.get("library/page").await;
    assert!(page["rows"].as_array().unwrap().iter().all(|r| r["plugin"] == "demo-books"), "{page}");
    assert!(!page["rows"].as_array().unwrap().is_empty());
    let taken = here.taken().await;
    assert_eq!(taken["items"][0]["running"], true, "{taken}");
    here.stop().await;

    // Of another server, or none: they went with the copy.
    let alone = Running::start(&dir, None, SignaturePolicy::Auto).await;
    assert_eq!(alone.ids().await, Vec::<String>::new());
    assert!(!dir.join("plugins").join("library.wasm").exists());
    assert_eq!(alone.get("plugins").await, json!([]));
}

#[tokio::test]
async fn a_module_changed_there_is_updated_here() {
    let tmp = TempDir::new("copy-updates");
    let there = Running::server(&tmp.path().join("there"), &modules(&["library"])).await;
    let here = Running::device(&tmp.path().join("here"), &there.ui).await;
    let before = here.hosted().await;
    here.pass().await;
    assert_eq!(here.hosted().await, before, "nothing changed");

    there.install("library", &changed("library", tmp.path())).await;
    here.pass().await;
    let after = here.hosted().await;
    assert_ne!(after, before);
    assert_eq!(after[0].1, there.hosted().await[0].1);
    assert_eq!(after[0].2, "followed");

    // One its server has no more stays: a plugin off there for a while
    // doesn't empty the device.
    let r = Client::new().delete(format!("{}/api/v1/host/plugins/library", there.ui)).send().await.unwrap();
    assert!(r.status().is_success());
    here.pass().await;
    assert_eq!(here.hosted().await, after);
}

/// One that opens the user's folders, say: theirs to install, and to update.
#[tokio::test]
async fn one_offered_is_installed_and_updated_only_when_asked() {
    let tmp = TempDir::new("copy-offered");
    let there = Running::server(&tmp.path().join("there"), &modules(&["device-sync"])).await;
    let here = Running::device(&tmp.path().join("here"), &there.ui).await;
    let ask = async || {
        let r = Client::new().post(format!("{}/api/v1/sync/plugins/device-sync", here.ui)).send().await.unwrap();
        assert_eq!(r.status(), StatusCode::OK, "{}", r.text().await.unwrap());
        here.state.follows.as_ref().unwrap().modules_settled().await;
    };
    let said = async || {
        let item = here.taken().await["items"][0].clone();
        (item["running"] == true, item["offered"] == true, item["progress"]["error"].clone())
    };
    assert_eq!((here.ids().await, said().await), (vec![], (false, true, Value::Null)), "offered, not taken");

    ask().await;
    let first = here.hosted().await;
    assert_eq!((first[0].1.as_str(), first[0].2.as_str()), (there.hosted().await[0].1.as_str(), "followed"));
    assert_eq!(said().await, (true, false, Value::Null));
    let grants = here.state.store.all_capability_grants().await.unwrap();
    assert!(grants.iter().all(|g| g.consumer != "device-sync"), "nothing approved with it");

    // A later version waits to be asked for.
    there.install("device-sync", &changed("device-sync", tmp.path())).await;
    here.pass().await;
    assert_eq!((here.hosted().await, said().await), (first.clone(), (true, true, Value::Null)));
    ask().await;
    assert_ne!(here.hosted().await, first);

    // Theirs to remove, and it stays away.
    let r = Client::new().delete(format!("{}/api/v1/host/plugins/device-sync", here.ui)).send().await.unwrap();
    assert!(r.status().is_success(), "{}", r.text().await.unwrap());
    here.pass().await;
    assert_eq!((here.ids().await, said().await), (vec![], (false, true, Value::Null)));

    // What isn't offered can't be asked for.
    let r = Client::new().post(format!("{}/api/v1/sync/plugins/library", here.ui)).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::NOT_FOUND);
}

/// A device whose folders hide other programs' files isn't offered one for
/// them; one installed there before says it does nothing, until removed.
#[tokio::test]
async fn one_for_shared_folders_is_not_offered_where_they_are_hidden() {
    let tmp = TempDir::new("copy-hidden");
    let there = Running::server(&tmp.path().join("there"), &modules(&["device-sync"])).await;
    let dir = tmp.path().join("here");
    let ask = async |at: &Running| {
        let r = Client::new().post(format!("{}/api/v1/sync/plugins/device-sync", at.ui)).send().await.unwrap();
        at.state.follows.as_ref().unwrap().modules_settled().await;
        r.status()
    };
    let here = Running::device(&dir, &there.ui).await;
    assert_eq!(ask(&here).await, StatusCode::OK);
    assert_eq!(here.taken().await["items"][0]["files_hidden"], Value::Null);
    here.stop().await;

    let here = Running::start_on(&dir, Some(&there.ui), SignaturePolicy::Auto, true, ANYWHERE).await;
    here.pass().await;
    let item = here.taken().await["items"][0].clone();
    assert_eq!((&item["running"], &item["files_hidden"]), (&json!(true), &json!(true)), "{item}");
    let r = Client::new().delete(format!("{}/api/v1/host/plugins/device-sync", here.ui)).send().await.unwrap();
    assert!(r.status().is_success(), "{}", r.text().await.unwrap());
    here.pass().await;
    assert_eq!(here.taken().await["items"], json!([]), "not offered");
    assert_eq!(ask(&here).await, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_servers_module_gains_nothing_unapproved() {
    let tmp = TempDir::new("copy-greedy");
    let there = Running::server(&tmp.path().join("there"), &modules(&["greedy"])).await;
    let dir = tmp.path().join("here");
    let here = Running::device(&dir, &there.ui).await;
    assert_eq!(here.ids().await, ["greedy"], "it runs");

    let tried = here.get("plugins/greedy/app/try").await;
    assert_eq!(tried["plugins"]["got"], true, "it reaches its server: {tried}");
    for unapproved in ["host", "capability", "users", "folder"] {
        assert_eq!(tried[unapproved]["got"], false, "{unapproved}: {tried}");
    }
    let shown = here.get("contributions").await;
    assert_eq!(shown["in_app"], json!([]), "framed");
    assert_eq!(shown["views"], json!([]), "one that offers services is off, its screens too, until switched on");
    let plugin = here.state.registry.find("greedy").unwrap();
    assert!(!here.state.registry.admitted(&plugin), "its services wait for the user");
    let grants = here.state.store.all_capability_grants().await.unwrap();
    assert!(grants.iter().all(|g| g.consumer != "greedy"), "nothing approved with it");

    // Where every install needs a signature, a server's module has none.
    here.stop().await;
    let strict = Running::start(&dir, Some(&there.ui), SignaturePolicy::Strict).await;
    strict.pass().await;
    assert_eq!(strict.ids().await, Vec::<String>::new());
    let taken = strict.taken().await;
    assert!(taken["items"][0]["progress"]["error"].as_str().unwrap().contains("strict signature checks"), "{taken}");
}
