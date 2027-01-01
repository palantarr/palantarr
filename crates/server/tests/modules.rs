//! The modules a server hands to devices: whose, by which digest, and to
//! whom. Plugins of their own process here; hosted ones are in
//! tests/stack.
#![allow(clippy::unwrap_used)]

mod common;

use std::path::PathBuf;

use async_trait::async_trait;
use common::Server;
use palantarr_sdk::{Manifest, OnDevices, runtime::Plugin, testing::TempDir};
use reqwest::{StatusCode, header};
use serde_json::{Value, json};

const ADA: &str = "ada@example.com";
const BO: &str = "bo@example.com";

/// A plugin for devices or not, its module at a path.
struct Shelf {
    id: &'static str,
    on_devices: OnDevices,
    module: Option<PathBuf>,
}

#[async_trait]
impl Plugin for Shelf {
    fn manifest(&self) -> Manifest {
        let view = palantarr_sdk::View {
            id: "main".into(),
            label: "Main".into(),
            icon: None,
            section: palantarr_sdk::Section::Main,
            order: 0,
            ui: palantarr_sdk::Ui { module: "main.js".into(), element: "x-main".into() },
            needs: None,
            by_media_type: false,
            unlisted: false,
            search_results: false,
            plugins_page: false,
            reads: vec![],
        };
        Manifest { on_devices: self.on_devices, views: vec![view], ..Manifest::new(self.id, "Shelf", "1.2.0") }
    }

    fn module(&self) -> Option<PathBuf> {
        self.module.clone()
    }
}

#[tokio::test]
async fn a_plugin_with_no_module_is_not_offered() {
    let tmp = TempDir::new("modules");
    let file = tmp.path().join("module.wasm");
    std::fs::write(&file, b"a module").unwrap();
    let server = Server::start(None, false).await;
    let shelf = |id, on_devices, module| Shelf { id, on_devices, module };
    for plugin in [
        shelf("shelf", OnDevices::Always, Some(file.clone())),
        shelf("bare", OnDevices::Always, None),
        shelf("gone", OnDevices::Always, Some(tmp.path().join("no.wasm"))),
        shelf("desk", OnDevices::No, Some(file.clone())),
        shelf("tool", OnDevices::OnRequestForSharedFolders, Some(file)),
    ] {
        assert!(server.register(plugin, None).await.status().is_success());
    }

    let list: Value = reqwest::get(format!("{}/api/v1/modules", server.ui)).await.unwrap().json().await.unwrap();
    let digest = palantarr_sdk::http::digest_tag(b"a module");
    let sha = digest.trim_matches('"').strip_prefix("sha256:").unwrap();
    let of = |id: &str, on_devices: &str| {
        json!({
            "plugin": id, "name": "Shelf", "version": "1.2.0", "sha256": sha, "size_bytes": 8, "on_devices": on_devices,
        })
    };
    let (only, offered) = (of("shelf", "always"), of("tool", "on_request_for_shared_folders"));
    assert_eq!(list, json!({ "modules": [only, offered], "failures": [] }));

    let module = async |id: &str| reqwest::get(format!("{}/api/v1/modules/{id}", server.ui)).await.unwrap();
    let r = module("shelf").await;
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(r.headers()[header::ETAG], digest.as_str());
    assert_eq!(r.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert_eq!(r.bytes().await.unwrap(), "a module");
    for none in ["bare", "gone", "desk", "unknown"] {
        assert_eq!(module(none).await.status(), StatusCode::NOT_FOUND, "{none}");
    }
}

#[tokio::test]
async fn a_module_goes_to_who_may_keep_things_offline_and_sees_its_plugin() {
    let tmp = TempDir::new("modules-users");
    let file = tmp.path().join("module.wasm");
    std::fs::write(&file, b"a module").unwrap();
    let server = Server::start(None, true).await;
    for id in ["shelf", "desk"] {
        let plugin = Shelf { id, on_devices: OnDevices::Always, module: Some(file.clone()) };
        assert!(server.register(plugin, None).await.status().is_success());
    }
    let http = reqwest::Client::new();
    let get = async |path: &str, user: &str| {
        let url = format!("{}/api/v1/{path}", server.ui);
        let r = http.get(url).header("X-Auth-Request-Email", user).send().await.unwrap();
        (r.status(), r.json::<Value>().await.unwrap_or_default())
    };
    let ask = async |method: reqwest::Method, path: &str, body: Value| {
        let r = http.request(method, format!("{}/api/v1/{path}", server.ui));
        let r = r.header("X-Auth-Request-Email", ADA).json(&body).send().await.unwrap();
        assert!(r.status().is_success(), "{path}: {}", r.status());
        r.json::<Value>().await.unwrap_or_default()
    };
    let ids = |list: &Value| -> Vec<String> {
        let modules = list["modules"].as_array().unwrap().iter();
        modules.map(|m| m["plugin"].as_str().unwrap().to_owned()).collect()
    };
    // The first is the admin.
    get("me", ADA).await;
    get("me", BO).await;
    assert_eq!(ids(&get("modules", BO).await.1), ["desk", "shelf"]);

    // Locked to a frontend, only its plugins'.
    let views = json!([{ "plugin": "shelf", "view": "main" }]);
    let frontend = json!({ "slug": "reading", "name": "Reading", "views": views, "allowed_groups": ["user"] });
    ask(reqwest::Method::POST, "frontends", frontend).await;
    let lock = json!({ "locks": [{ "group": "user", "frontend_slug": "reading" }] });
    ask(reqwest::Method::PUT, "frontends/locks", lock).await;
    assert_eq!(ids(&get("modules", BO).await.1), ["shelf"]);
    assert_eq!(get("modules/shelf", BO).await.0, StatusCode::OK);
    assert_eq!(get("modules/desk", BO).await.0, StatusCode::NOT_FOUND);

    // Without `keep_offline`, none.
    let group = json!({ "label": "Only", "permissions": ["browse"] });
    let group = ask(reqwest::Method::POST, "groups", group).await["id"].clone();
    ask(reqwest::Method::PUT, &format!("users/{BO}"), json!({ "group": group })).await;
    for path in ["modules", "modules/shelf"] {
        assert_eq!(get(path, BO).await.0, StatusCode::FORBIDDEN, "{path}");
    }
}

#[tokio::test]
async fn one_an_admin_switched_off_isnt_handed_to_a_device() {
    let tmp = TempDir::new("modules-off");
    let file = tmp.path().join("module.wasm");
    std::fs::write(&file, b"a module").unwrap();
    let server = Server::start(None, false).await;
    let plugin = Shelf { id: "shelf", on_devices: OnDevices::Always, module: Some(file) };
    assert!(server.register(plugin, None).await.status().is_success());
    let http = palantarr_sdk::testing::client();
    let at = |path: &str| format!("{}/api/v1/{path}", server.ui);
    for (enabled, handed) in [(false, StatusCode::NOT_FOUND), (true, StatusCode::OK)] {
        let put = http.put(at("plugins/shelf/switch")).json(&json!({ "enabled": enabled })).send().await.unwrap();
        assert_eq!(put.status(), StatusCode::OK);
        let list: Value = http.get(at("modules")).send().await.unwrap().json().await.unwrap();
        assert_eq!(list["modules"].as_array().unwrap().len(), usize::from(enabled), "{list}");
        assert_eq!(http.get(at("modules/shelf")).send().await.unwrap().status(), handed);
    }
}
