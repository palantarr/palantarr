//! Real plugins as WebAssembly components in the server's in-process plugin
//! host: installed, served, configured and uninstalled; reaching an
//! upstream over WASI HTTP; and the native plugins (reports, requests, age
//! restriction) working together in Wasmtime. Needs `--features plugin-host`.

#![cfg(feature = "plugin-host")]
#![allow(clippy::unwrap_used)]

use palantarr_sdk::{HostInstallRequest, HostMode, HostStatus};
use palantarr_server::{
    api::{AppState, router},
    plugin_host::{HostConfig, check_startup},
    registry::Registry,
};
use palantarr_stack_tests::{
    components::{self, file_url},
    hosted::{Hosted, On},
    requests::Ui,
};
use palantarr_store::Store;
use reqwest::StatusCode;
use serde_json::Value;

/// The plugins these tests run as components.
const COMPONENTS: &[&str] = &[
    "demo-manga-comics",
    "demo-books",
    "llm",
    "greedy",
    "reports",
    "palantarr-requests",
    "age-restriction",
    "registry",
];

fn component(plugin: &str) -> std::path::PathBuf {
    components::component(COMPONENTS, plugin)
}

#[tokio::test]
async fn wasm_host_installs_serves_and_uninstalls_real_component() {
    use palantarr_server::plugin_host::PluginHost;

    let wasm_path = component("demo-manga-comics");

    let tmp = palantarr_sdk::testing::TempDir::new("wasm-test");
    let tmp_dir = tmp.path().to_owned();

    let store = Store::in_memory().await.unwrap();
    let registry = Registry::new();
    let cfg = HostConfig { enabled: true, data_dir: Some(tmp_dir.clone()), ..Default::default() };
    check_startup(&cfg).unwrap();
    let host = PluginHost::start(cfg, registry.clone(), store.clone()).await.unwrap();
    let base = palantarr_stack_tests::spawn(router(AppState::new(registry, store, None, false).with_host(host))).await;
    let http = reqwest::Client::new();

    // 1. Mismatched SHA-256 is rejected.
    let bad = HostInstallRequest {
        id: "demo-manga-comics".into(),
        version: None,
        wasm: file_url(&wasm_path),
        image: None,
        sha256: Some("0".repeat(64)),
        signer: None,
        require_signature: None,
        approve: vec![],
        listed: false,
    };
    let resp = http.post(format!("{base}/api/v1/host/install")).json(&bad).send().await.unwrap();
    assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);

    // 2. Valid install succeeds and persists to `<data_dir>/plugins/`.
    let good = HostInstallRequest {
        id: "demo-manga-comics".into(),
        version: None,
        wasm: file_url(&wasm_path),
        image: None,
        sha256: None,
        signer: None,
        require_signature: None,
        approve: vec![],
        listed: false,
    };
    let resp = http.post(format!("{base}/api/v1/host/install")).json(&good).send().await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(tmp_dir.join("plugins").join("demo-manga-comics.wasm").is_file());

    // 3. `/api/v1/host` and `/api/v1/plugins` report the hosted Wasm plugin.
    let status: HostStatus = http.get(format!("{base}/api/v1/host")).send().await.unwrap().json().await.unwrap();
    assert!(status.enabled);
    assert_eq!(status.mode, HostMode::Wasm);
    assert_eq!(status.plugins.len(), 1);
    assert_eq!(status.plugins[0].id, "demo-manga-comics");

    let plugins: Value = http.get(format!("{base}/api/v1/plugins")).send().await.unwrap().json().await.unwrap();
    let listed = plugins.as_array().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["id"], "demo-manga-comics");
    assert_eq!(listed[0]["install"]["kind"], "wasm");
    assert_eq!(listed[0]["install"]["name"], "ui");

    // Its loopback bridge answers only the server (the key it was issued),
    // but its manifest and health are anyone's.
    let bridge = listed[0]["url"].as_str().unwrap();
    let unkeyed = http.get(format!("{bridge}/v1/library")).send().await.unwrap();
    assert_eq!(unkeyed.status(), StatusCode::UNAUTHORIZED);
    let wrong = http.get(format!("{bridge}/v1/library")).header("x-palantarr-key", "guess").send().await.unwrap();
    assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(http.get(format!("{bridge}/v1/manifest")).send().await.unwrap().status(), StatusCode::OK);

    // 4. Library, search, and plugin docs all answer through Wasmtime.
    let lib: Value = http.get(format!("{base}/api/v1/library/page")).send().await.unwrap().json().await.unwrap();
    let items = lib["rows"].as_array().unwrap();
    assert!(!items.is_empty());

    let query = items[0]["title"].as_str().unwrap().split_whitespace().next().unwrap();
    let search: Value = http.get(format!("{base}/api/v1/search?q={query}")).send().await.unwrap().json().await.unwrap();
    assert!(!search["results"].as_array().unwrap().is_empty());

    let docs_resp = http.get(format!("{base}/api/v1/plugins/demo-manga-comics/docs/README.md")).send().await.unwrap();
    assert_eq!(docs_resp.status(), StatusCode::OK);

    // 5. Doctor reports the plugin host check healthy with 1 hosted plugin.
    let checks = Ui(base.clone()).doctor_checks("admin@example.com").await;
    let host_check = checks.iter().find(|c| c["id"] == "plugin-host").unwrap();
    assert_eq!(host_check["ok"], true);
    assert!(host_check["message"].as_str().unwrap().contains("1 plugin hosted"));

    // 6. Uninstall removes it from the host, registry, store and disk; a
    // file it can't remove (here a folder in its place) is said.
    let module = tmp_dir.join("plugins").join("demo-manga-comics.wasm");
    std::fs::remove_file(&module).unwrap();
    std::fs::create_dir(&module).unwrap();
    let resp = http.delete(format!("{base}/api/v1/host/plugins/demo-manga-comics")).send().await.unwrap();
    assert!(!resp.status().is_success());
    assert!(resp.text().await.unwrap().contains("demo-manga-comics.wasm"));

    let plugins: Value = http.get(format!("{base}/api/v1/plugins")).send().await.unwrap().json().await.unwrap();
    assert!(plugins.as_array().unwrap().is_empty());
}

/// A backup holds the database, not `/data/plugins`: restored onto a fresh
/// volume, a plugin installed from the app is fetched again from its
/// source, by its install record, and one whose source now serves another
/// module isn't loaded.
#[tokio::test]
async fn an_installed_plugin_missing_from_disk_is_fetched_again_and_held_to_its_hash() {
    use palantarr_server::plugin_host::PluginHost;

    let served = std::sync::Arc::new(std::sync::Mutex::new(std::fs::read(component("demo-manga-comics")).unwrap()));
    let module = served.clone();
    let app = axum::Router::new()
        .route("/plugin.wasm", axum::routing::get(move || async move { module.lock().unwrap().clone() }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let source = format!("http://{}/plugin.wasm", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let store = Store::in_memory().await.unwrap();
    let start = |data: std::path::PathBuf| {
        let store = store.clone();
        async move {
            let registry = Registry::new();
            let cfg = HostConfig { enabled: true, data_dir: Some(data), ..Default::default() };
            PluginHost::start(cfg, registry, store).await.unwrap()
        }
    };
    let first = palantarr_sdk::testing::TempDir::new("wasm-refetch-a");
    let host = start(first.path().to_owned()).await;
    let req = HostInstallRequest {
        id: "demo-manga-comics".into(),
        version: None,
        wasm: source.clone(),
        image: None,
        sha256: None,
        signer: None,
        require_signature: Some(false),
        approve: vec![],
        listed: false,
    };
    host.install(req).await.unwrap();
    drop(host);

    // The same store, a fresh data volume: fetched again, and running.
    let fresh = palantarr_sdk::testing::TempDir::new("wasm-refetch-b");
    let host = start(fresh.path().to_owned()).await;
    let status = host.status().await;
    assert_eq!(status.plugins.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["demo-manga-comics"]);
    assert!(fresh.path().join("plugins").join("demo-manga-comics.wasm").is_file());
    drop(host);

    // Its source serves another module now: refused, and said.
    *served.lock().unwrap() = std::fs::read(component("demo-books")).unwrap();
    let other = palantarr_sdk::testing::TempDir::new("wasm-refetch-c");
    let host = start(other.path().to_owned()).await;
    assert!(host.status().await.plugins.is_empty());
    assert!(!other.path().join("plugins").join("demo-manga-comics.wasm").exists());
    let errors = host.errors().await;
    assert!(errors.iter().any(|(id, e)| id == "demo-manga-comics" && e.contains("sha256")), "{errors:?}");
}

/// A backup restored onto a fresh volume the server has already written
/// to (its default plugins installed first, from another release): a
/// module on disk that isn't its record's is fetched again by its source,
/// like a missing one.
#[tokio::test]
async fn a_module_on_disk_that_isnt_its_records_is_fetched_again() {
    use palantarr_server::plugin_host::PluginHost;

    let recorded = std::fs::read(component("demo-manga-comics")).unwrap();
    let module = recorded.clone();
    let app = axum::Router::new().route("/plugin.wasm", axum::routing::get(move || async move { module.clone() }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let source = format!("http://{}/plugin.wasm", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let store = Store::in_memory().await.unwrap();
    let data = palantarr_sdk::testing::TempDir::new("wasm-other-module");
    let start = || {
        let cfg = HostConfig { enabled: true, data_dir: Some(data.path().to_owned()), ..Default::default() };
        PluginHost::start(cfg, Registry::new(), store.clone())
    };
    let host = start().await.unwrap();
    let req = HostInstallRequest {
        id: "demo-manga-comics".into(),
        version: None,
        wasm: source,
        image: None,
        sha256: None,
        signer: None,
        require_signature: Some(false),
        approve: vec![],
        listed: false,
    };
    host.install(req).await.unwrap();
    drop(host);

    // Another module where its record's should be.
    let path = data.path().join("plugins").join("demo-manga-comics.wasm");
    std::fs::write(&path, std::fs::read(component("demo-books")).unwrap()).unwrap();

    let host = start().await.unwrap();
    assert_eq!(host.errors().await, []);
    let status = host.status().await;
    assert_eq!(status.plugins.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["demo-manga-comics"]);
    assert!(std::fs::read(&path).unwrap() == recorded, "the record's module is back on disk");
}

/// Under `strict`, a plugin installed from the app was verified then: it
/// starts again by what was verified (its record's source pinned to the
/// verified digest, its module held to its hash). One installed unverified
/// (under a laxer mode) doesn't.
#[tokio::test]
async fn under_strict_a_plugin_verified_at_install_starts_again() {
    use palantarr_server::{plugin_host::PluginHost, signing::SignaturePolicy};

    let store = Store::in_memory().await.unwrap();
    let data = palantarr_sdk::testing::TempDir::new("wasm-strict-restart");
    let cfg = HostConfig { enabled: true, data_dir: Some(data.path().to_owned()), ..Default::default() };
    let host = PluginHost::start(cfg, Registry::new(), store.clone()).await.unwrap();
    for id in ["demo-manga-comics", "demo-books"] {
        host.install(HostInstallRequest::wasm(id, file_url(&component(id)))).await.unwrap();
    }
    drop(host);
    // As a verified install records it: from what was verified, by its digest.
    let digest = format!("sha256:{}", "d".repeat(64));
    let records = store.hosted_plugins().await.unwrap();
    let mut verified = records.into_iter().find(|r| r.id == "demo-manga-comics").unwrap();
    verified.source = format!("registry.example/plugins/demo-manga-comics@{digest}");
    store.record_hosted_plugin(&verified).await.unwrap();
    let signer = palantarr_store::plugin_trust::SignedBy {
        issuer: "https://issuer.example",
        identity: "signer",
        ..Default::default()
    };
    store.record_plugin_signature(&verified.id, Some(&signer), Some(&digest)).await.unwrap();

    let cfg = HostConfig {
        enabled: true,
        data_dir: Some(data.path().to_owned()),
        sig_policy: SignaturePolicy::Strict,
        ..Default::default()
    };
    let host = PluginHost::start(cfg, Registry::new(), store.clone()).await.unwrap();
    let status = host.status().await;
    assert_eq!(status.plugins.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["demo-manga-comics"]);
    let errors = host.errors().await;
    assert!(errors.iter().any(|(id, e)| id == "demo-books" && e.contains("strict")), "{errors:?}");
}

#[tokio::test]
async fn declarative_wasm_plugin_cannot_be_uninstalled_from_ui() {
    use palantarr_server::plugin_host::PluginHost;

    let wasm_path = component("demo-manga-comics");

    let store = Store::in_memory().await.unwrap();
    let registry = Registry::new();
    let cfg = HostConfig {
        enabled: true,
        declarative: vec![format!("demo-manga-comics={}", file_url(&wasm_path))],
        ..Default::default()
    };
    let host = PluginHost::start(cfg, registry.clone(), store.clone()).await.unwrap();
    let base = palantarr_stack_tests::spawn(router(AppState::new(registry, store, None, false).with_host(host))).await;
    let http = reqwest::Client::new();

    let status: HostStatus = http.get(format!("{base}/api/v1/host")).send().await.unwrap().json().await.unwrap();
    assert_eq!(status.plugins.len(), 1);
    assert_eq!(status.plugins[0].managed_by, palantarr_sdk::ManagedBy::Declarative);

    let resp = http.delete(format!("{base}/api/v1/host/plugins/demo-manga-comics")).send().await.unwrap();
    assert_eq!(resp.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn wasm_plugin_reads_admin_settings_and_calls_server_host_store() {
    use palantarr_server::{api::plugin_router, plugin_host::PluginHost, secrets::Sealer};

    let wasm_path = component("demo-books");

    let store = Store::in_memory().await.unwrap();
    let registry = Registry::new();
    let sealer = Sealer::from_key(&"k".repeat(32)).unwrap();

    // Start plugin port first so the host knows its loopback URL for WASI callbacks.
    let plugin_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let plugin_url = format!("http://{}", plugin_listener.local_addr().unwrap());

    let cfg = HostConfig {
        enabled: true,
        server_plugin_url: Some(plugin_url),
        sealer: Some(sealer.clone()),
        ..Default::default()
    };
    let host = PluginHost::start(cfg, registry.clone(), store.clone()).await.unwrap();
    let state = AppState::new(registry, store, None, false).with_sealer(sealer).with_host(host);
    let plugin_app = plugin_router(state.clone());
    tokio::spawn(async move { axum::serve(plugin_listener, plugin_app).await.unwrap() });
    let base = palantarr_stack_tests::spawn(router(state)).await;
    let http = reqwest::Client::new();

    // Install demo-books.wasm.
    let req = HostInstallRequest {
        id: "demo-books".into(),
        version: None,
        wasm: file_url(&wasm_path),
        image: None,
        sha256: None,
        signer: None,
        require_signature: None,
        approve: vec![],
        listed: false,
    };
    let resp = http.post(format!("{base}/api/v1/host/install")).json(&req).send().await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // Store a regular setting + a sealed secret, and verify demo-books.wasm sees both immediately.
    let resp = http
        .put(format!("{base}/api/v1/plugins/demo-books/settings"))
        .json(&serde_json::json!({ "values": { "wantedCaption": "on wishlist", "catalogueKey": "top-secret" } }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let fill: Value =
        http.get(format!("{base}/api/v1/fills/demo-books/wanted")).send().await.unwrap().json().await.unwrap();
    assert_eq!(fill["caption"], "on wishlist · key set");

    // Exercise WASI outgoing HTTP -> server plugin_router -> SQLite user store via Book notes!
    let save = http
        .post(format!("{base}/api/v1/plugins/demo-books/app/notes/b1"))
        .json(&serde_json::json!({ "text": "great read from wasm" }))
        .send()
        .await
        .unwrap();
    assert_eq!(save.status(), StatusCode::OK);

    let notes: Value =
        http.get(format!("{base}/api/v1/plugins/demo-books/app/notes")).send().await.unwrap().json().await.unwrap();
    assert_eq!(notes["notes"]["b1"], "great read from wasm");
}

/// A store hosted as a component has no files: a release's index is the one
/// its server carries, not main's.
#[tokio::test]
async fn a_hosted_store_lists_the_plugins_of_its_servers_release() {
    use palantarr_server::{api::plugin_router, plugin_host::PluginHost};

    let entry = "{id: shelf, name: Shelf, description: d, kind: native, status: planned, icon: 'data:image/svg+xml,x'}";
    let index = format!("version: 1\nplugins:\n  - {entry}\n");
    let store = Store::in_memory().await.unwrap();
    let registry = Registry::new();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let server_plugin_url = Some(format!("http://{}", listener.local_addr().unwrap()));
    let cfg = HostConfig { enabled: true, server_plugin_url, ..Default::default() };
    let host = PluginHost::start(cfg, registry.clone(), store.clone()).await.unwrap();
    let state = AppState::new(registry, store, None, false)
        .with_host(host)
        .with_carried_index(palantarr_sdk::CarriedIndex { version: "1.2.0".into(), index });
    let plugins = plugin_router(state.clone());
    tokio::spawn(async move { axum::serve(listener, plugins).await.unwrap() });
    let base = palantarr_stack_tests::spawn(router(state)).await;
    let http = reqwest::Client::new();

    let req = HostInstallRequest {
        approve: vec!["acts-with.manage_plugins".into()],
        ..HostInstallRequest::wasm("registry", file_url(&component("registry")))
    };
    let installed = http.post(format!("{base}/api/v1/host/install")).json(&req).send().await.unwrap();
    assert_eq!(installed.status(), StatusCode::OK);
    let listed = http.get(format!("{base}/api/v1/plugins/registry/app/listings")).send().await.unwrap();
    let listed: Value = listed.json().await.unwrap();
    let source = &listed["registries"][0];
    assert!(source["url"].as_str().is_some_and(|u| u.contains("/v1.2.0/registry/")), "{listed}");
    assert_eq!(source["plugins"], 1, "{listed}");
}

#[tokio::test]
async fn extracted_plugins_reports_requests_and_age_restriction_run_in_wasmtime() {
    use palantarr_server::{api::plugin_router, plugin_host::PluginHost};

    let store = Store::in_memory().await.unwrap();
    let registry = Registry::new();

    let plugin_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let plugin_url = format!("http://{}", plugin_listener.local_addr().unwrap());

    let cfg = HostConfig { enabled: true, server_plugin_url: Some(plugin_url), ..Default::default() };
    let host = PluginHost::start(cfg, registry.clone(), store.clone()).await.unwrap();
    let state = AppState::new(registry, store, None, true)
        .with_login_secret(palantarr_server::testing::LOGIN_SECRET)
        .with_admins(vec!["admin@example.com".into()])
        .with_host(host);
    let plugin_app = plugin_router(state.clone());
    tokio::spawn(async move { axum::serve(plugin_listener, plugin_app).await.unwrap() });
    let base = palantarr_stack_tests::spawn(router(state)).await;
    let http = reqwest::Client::new();

    let as_admin = |req: reqwest::RequestBuilder| req.header("X-Auth-Request-Email", "admin@example.com");
    let as_user = |req: reqwest::RequestBuilder| req.header("X-Auth-Request-Email", "user@example.com");

    // Install all 4 components as real wasm32-wasip2 artifacts.
    for id in ["demo-books", "reports", "palantarr-requests", "age-restriction"] {
        let path = component(id);
        let req = HostInstallRequest {
            id: id.into(),
            version: None,
            wasm: file_url(&path),
            image: None,
            sha256: None,
            signer: None,
            require_signature: None,
            approve: vec![],
            listed: false,
        };
        let resp = as_admin(http.post(format!("{base}/api/v1/host/install"))).json(&req).send().await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "failed to install {id}: {}", resp.text().await.unwrap_or_default());
    }

    // 1. Reports (.wasm) queries the merged library over WASI HTTP and counts demo-books' 6 books.
    let report_resp = as_user(http.post(format!("{base}/api/v1/plugins/reports/app/run")))
        .json(&serde_json::json!({
            "spec": { "name": "by-type", "render": "bar", "series": [{ "source": "library", "group_by": "media_type" }] }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(report_resp.status(), StatusCode::OK);
    let report: Value = report_resp.json().await.unwrap();
    let points = report["result"]["series"][0]["points"].as_array().unwrap();
    assert!(
        points.iter().any(|p| p["label"] == "book" && p["value"] == 6.0),
        "expected book=6.0 in report output, got {report}"
    );

    // 2. Requests (.wasm).
    a_request_is_made_approved_and_withdrawn(&http, &base).await;

    // 3. Age restriction (.wasm): admin restricts user@ to rated-0+ (hide unrated); user sees 0 items, admin sees all 9.
    let limits: Value = as_admin(http.get(format!("{base}/api/v1/plugins/age-restriction/app/limits")))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let version = limits["version"].as_u64().unwrap_or(0);
    let set_resp = as_admin(http.post(format!("{base}/api/v1/plugins/age-restriction/app/limits")))
        .json(&serde_json::json!({
            "scope": "user",
            "id": "user@example.com",
            "version": version,
            "limit": { "max_age": 0, "hide_unrated": true }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(set_resp.status(), StatusCode::OK);

    let user_lib: Value =
        as_user(http.get(format!("{base}/api/v1/library/page"))).send().await.unwrap().json().await.unwrap();
    assert_eq!(user_lib["rows"].as_array().unwrap().len(), 0, "expected unrated items hidden for user: {user_lib}");

    let admin_lib: Value =
        as_admin(http.get(format!("{base}/api/v1/library/page"))).send().await.unwrap().json().await.unwrap();
    assert_eq!(
        admin_lib["rows"].as_array().unwrap().len(),
        9,
        "admin should still see all 6 books and 3 readings: {admin_lib}"
    );
}

/// Requests (.wasm): a user makes a waiting request, an admin approves it
/// (forwarded to demo-books.wasm), and the user withdraws it.
async fn a_request_is_made_approved_and_withdrawn(http: &reqwest::Client, base: &str) {
    let as_admin = |req: reqwest::RequestBuilder| req.header("X-Auth-Request-Email", "admin@example.com");
    let as_user = |req: reqwest::RequestBuilder| req.header("X-Auth-Request-Email", "user@example.com");
    // A user creates a waiting request, admin approves (forwarding to demo-books.wasm), user withdraws.
    let made_resp = as_user(http.post(format!("{base}/api/v1/plugins/palantarr-requests/app/requests")))
        .json(&serde_json::json!({
            "plugin": "demo-books",
            "media_type": "book",
            "item_id": "b5",
            "title": "A Map of Small Rivers"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(made_resp.status(), StatusCode::OK);
    let made: Value = made_resp.json().await.unwrap();
    assert_eq!(made["status"], "waiting");
    let key = made["key"].as_str().unwrap().to_owned();

    let approved_resp = as_admin(http.post(format!("{base}/api/v1/plugins/palantarr-requests/app/approve")))
        .json(&serde_json::json!({ "key": key }))
        .send()
        .await
        .unwrap();
    assert_eq!(approved_resp.status(), StatusCode::OK);
    let approved: Value = approved_resp.json().await.unwrap();
    assert_eq!(approved["status"], "approved");

    let mine: Value = as_user(http.get(format!("{base}/api/v1/plugins/palantarr-requests/app/mine")))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(mine["requests"].as_array().unwrap().iter().any(|r| r["item_id"] == "b5"));

    let withdraw = as_user(http.post(format!("{base}/api/v1/plugins/palantarr-requests/app/withdraw")))
        .json(&serde_json::json!({ "key": key }))
        .send()
        .await
        .unwrap();
    assert_eq!(withdraw.status(), StatusCode::OK);
}

/// The settings that connect the assistant to a model at `url`.
fn connected(url: &str) -> Value {
    serde_json::json!({ "connections": [{ "name": "fake", "kind": "openai", "baseUrl": url, "model": "fake-1" }] })
}

/// What the assistant's asked, by its capability.
fn question() -> Value {
    serde_json::to_value(palantarr_sdk::LlmRequest {
        task: "test".into(),
        system: None,
        prompt: "Which way?".into(),
        json: false,
        max_tokens: None,
    })
    .unwrap()
}

/// `app` served on a port of its own; its address.
async fn upstream(app: axum::Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

/// The host opens what an admin's settings name to the component.
#[tokio::test]
async fn a_component_reaches_the_upstream_an_admin_set() {
    use axum::{Json, Router, routing::post};

    let answer = serde_json::json!({ "choices": [{ "message": { "role": "assistant", "content": "North." } }] });
    let model = Router::new().route("/v1/chat/completions", post(async move || Json(answer)));
    let url = upstream(model).await;
    let hosted = Hosted::start("llm", &component("llm"), connected(&format!("{url}/v1"))).await;
    let got = hosted.call("llm", question()).await;
    assert_eq!((&got["text"], &got["connection"]), (&Value::from("North."), &Value::from("fake")), "{got}");
    assert_eq!(hosted.check("connections").await["ok"], true);
}

#[tokio::test]
async fn a_hosted_call_ends_by_its_deadline_whatever_its_upstream_does() {
    // An upstream that takes the connection and never answers.
    let url = upstream(axum::Router::new().fallback(std::future::pending::<&'static str>)).await;
    let on = On { call_timeout: Some(std::time::Duration::from_secs(2)), ..On::default() };
    let hosted = Hosted::start_on("llm", &component("llm"), connected(&url), on).await;
    let call = hosted.http.post(format!("{}/v1/capabilities/llm", hosted.bridge)).json(&question());
    let call = call.header("x-palantarr-key", &hosted.key).send();
    let resp = palantarr_sdk::testing::comes("its end by its deadline", call).await.unwrap();
    assert_eq!(resp.status(), StatusCode::GATEWAY_TIMEOUT);
}

/// Testing an entry before it's saved opens none of its hosts: only saved
/// settings do, so nothing else the plugin runs meanwhile reaches it either.
#[tokio::test]
async fn testing_an_unsaved_entry_opens_none_of_its_hosts() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    let asked = Arc::new(AtomicUsize::new(0));
    let counted = asked.clone();
    let url = upstream(axum::Router::new().fallback(move || async move {
        counted.fetch_add(1, Ordering::SeqCst);
        "{}"
    }))
    .await;
    let hosted = Hosted::start("llm", &component("llm"), serde_json::json!({})).await;
    let entry = serde_json::json!({ "entry": connected(&url)["connections"][0] });
    let test = format!("{}/api/v1/plugins/llm/settings/connections/test", hosted.base);
    let outcome: Value = hosted.http.post(test).json(&entry).send().await.unwrap().json().await.unwrap();
    assert_eq!(outcome["ok"], false, "{outcome}");
    assert_eq!(asked.load(Ordering::SeqCst), 0, "the unsaved entry's host was reached: {outcome}");
}

#[tokio::test]
async fn a_hosted_plugins_handler_error_reaches_the_server_log() {
    use palantarr_server::plugin_host::PluginHost;

    let logged = palantarr_sdk::testing::Logs::capture();

    // No plugin port: it can't reach its server, so handling fails.
    let store = Store::in_memory().await.unwrap();
    let registry = Registry::new();
    let cfg = HostConfig { enabled: true, ..Default::default() };
    let host = PluginHost::start(cfg, registry.clone(), store.clone()).await.unwrap();
    let base =
        palantarr_stack_tests::spawn(router(AppState::new(registry.clone(), store, None, false).with_host(host))).await;
    let http = reqwest::Client::new();
    let req = HostInstallRequest::wasm("greedy", file_url(&component("greedy")));
    let resp = http.post(format!("{base}/api/v1/host/install")).json(&req).send().await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK, "{}", resp.text().await.unwrap_or_default());

    let plugins: Value = http.get(format!("{base}/api/v1/plugins")).send().await.unwrap().json().await.unwrap();
    let bridge = plugins[0]["url"].as_str().unwrap().to_owned();
    let key = registry.key_of("greedy").unwrap();
    let event = serde_json::json!({
        "id": "e1",
        "kind": "media.added",
        "plugin": "another",
        "payload": {},
        "at": "2026-12-04T00:00:00Z",
    });
    let resp =
        http.post(format!("{bridge}/v1/events")).header("x-palantarr-key", key).json(&event).send().await.unwrap();
    assert_eq!(resp.status(), StatusCode::ACCEPTED, "{}", resp.text().await.unwrap_or_default());

    let wanted = |log: &str| {
        log.lines().any(|l| {
            l.contains("WARN") && l.contains("plugin=greedy") && l.contains("event e1 (media.added): handling failed")
        })
    };
    palantarr_sdk::testing::eventually(|| async { logged.text() }, |l| wanted(l)).await;
    assert!(wanted(&logged.text()), "the handler's error isn't in the server log:\n{}", logged.text());
}
