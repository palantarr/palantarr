//! The plugin store (the registry plugin) installing on Kubernetes: a
//! listing's image, resolved from a registry's index, deployed by the
//! server's installer against a fake Kubernetes API; and uninstalled.
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use palantarr_sdk::testing::eventually;
use palantarr_sdk::{HostInstallRequest, HostMode, HostStatus};
use palantarr_server::{
    api::AppState,
    registry::Registry,
    testing::{FakeK8s, spawn_fake_k8s},
};
use palantarr_stack_tests::{Server, requests::Ui};
use palantarr_store::Store;
use reqwest::Method;
use serde_json::json;

const ADMIN: &str = "admin@example.com";
const USER: &str = "user@example.com";

/// A registry index in `dir` with an image-only plugin (no wasm artifact);
/// its URL.
fn write_index(dir: &std::path::Path) -> String {
    let index_path = dir.join("index.yaml");
    std::fs::write(
        &index_path,
        r#"version: 1
plugins:
  - id: custom-books
    name: Custom Books
    description: Container-only test plugin
    kind: native
    status: tested-deployed
    icon: "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg'/>"
    media_types: [book]
    contract: v1
    versions:
      - version: 1.2.3
        image: ghcr.io/palantarr/images/palantarr-plugin-custom-books:1.2.3
"#,
    )
    .unwrap();
    format!("file://{}", index_path.to_string_lossy().replace('\\', "/"))
}

/// A server installing on the Kubernetes API at `api_url`, with the
/// registry plugin reading only `index_url`; admin and user signed in.
async fn stack(api_url: String, index_url: &str) -> (Server, Ui) {
    let store = Store::in_memory().await.unwrap();
    // The registry plugin reads only the test's index, which signs nothing:
    // an admin allowed unsigned installs from it.
    store
        .change_plugin_settings(
            "registry",
            &[palantarr_store::plugin_settings::SettingChange::Set {
                id: "indexes",
                value: json!([{ "url": index_url, "allowUnsigned": true }]).to_string(),
                secret: false,
            }],
        )
        .await
        .unwrap();

    let registry = Registry::new();
    let k8s = palantarr_server::testing::installer(api_url, registry.clone(), store.clone());

    let state = AppState::new(registry, store, None, true)
        .with_login_secret(palantarr_server::testing::LOGIN_SECRET)
        .with_admins(vec![ADMIN.into()])
        .with_k8s_installer(Some(k8s));

    let server = Server::with_state(state).await;
    server.run(palantarr_plugin_registry::Registry::new()).await;
    let ui = Ui(server.ui.clone());
    // Register both users via /me so RBAC knows admin vs user.
    ui.get("me", ADMIN).await;
    ui.get("me", USER).await;
    (server, ui)
}

/// An install of `image` as plugin `id`, unsigned.
fn image_install(id: &str, version: &str, image: &str) -> HostInstallRequest {
    HostInstallRequest {
        version: Some(version.into()),
        require_signature: Some(false),
        ..HostInstallRequest::image(id, image)
    }
}

/// The Doctor's `plugin-host` check, healthy; its message.
async fn plugin_host(ui: &Ui) -> String {
    let checks = ui.doctor_checks(ADMIN).await;
    let host_check = checks.iter().find(|c| c["id"] == "plugin-host").unwrap();
    assert_eq!(host_check["ok"], true);
    host_check["message"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn k8s_installer_enforces_rbac_reports_doctor_and_installs_via_registry_store() {
    let fake_k8s = FakeK8s::default();
    let tmp = palantarr_sdk::testing::TempDir::new("k8s-index");
    let (_server, ui) = stack(spawn_fake_k8s(fake_k8s.clone()).await, &write_index(tmp.path())).await;

    // 1. `/api/v1/host` reports Kubernetes mode.
    let status: HostStatus = serde_json::from_value(ui.get("host", USER).await.1).unwrap();
    assert!(status.enabled);
    assert_eq!(status.mode, HostMode::Kubernetes);
    assert!(status.plugins.is_empty());

    // 2. Doctor's `plugin-host` check reports Kubernetes installer healthy with 0 managed pods.
    let message = plugin_host(&ui).await;
    assert!(message.contains("Kubernetes installer"));
    assert!(message.contains("no managed pods"));

    // 3. RBAC: regular user cannot install or uninstall via `/api/v1/host*` or via the registry store.
    let image = "ghcr.io/palantarr/images/palantarr-plugin-custom-books:1.2.3";
    let raw_req = image_install("custom-books", "1.2.3", image);
    assert_eq!(ui.call(Method::POST, "host/install", USER).json(&raw_req).send().await.unwrap().status(), 403);
    assert_eq!(ui.call(Method::DELETE, "host/plugins/custom-books", USER).send().await.unwrap().status(), 403);

    // The registry answers.
    eventually(|| ui.get("plugins/registry/app/listings", ADMIN), |r| r.0 == 200).await;
    let custom_books = json!({ "id": "custom-books" });
    assert_eq!(ui.post("plugins/registry/app/install", USER, custom_books.clone()).await.0, 403);

    // 4. Admin installs `custom-books` through the registry store: resolves `version.image` and creates Deployment + Service.
    let (status, answer) = ui.post("plugins/registry/app/install", ADMIN, custom_books.clone()).await;
    assert_eq!(status, 200, "install failed: {answer}");

    let dep = fake_k8s.get("deployments", "palantarr-plugin-custom-books").unwrap();
    assert_eq!(dep["spec"]["template"]["spec"]["containers"][0]["image"], image);
    let env = dep["spec"]["template"]["spec"]["containers"][0]["env"].as_array().unwrap();
    assert!(env.iter().any(|e| e["name"] == "PALANTARR_INSTALL_SOURCE" && e["value"] == "kubernetes"));
    assert!(env.iter().any(|e| e["name"] == "PALANTARR_PLUGIN_TOKEN"
        && e["valueFrom"]["secretKeyRef"]["name"] == "palantarr-plugin-custom-books"));
    assert!(fake_k8s.get("services", "palantarr-plugin-custom-books").is_some());

    // 5. Doctor now reports 1 managed pod.
    assert!(plugin_host(&ui).await.contains("1 managed pod"));

    // 6. Admin uninstalls through the registry store -> deletes Deployment + Service.
    assert_eq!(ui.post("plugins/registry/app/uninstall", ADMIN, custom_books).await.0, 200);
    assert!(fake_k8s.get("deployments", "palantarr-plugin-custom-books").is_none());
    assert!(fake_k8s.get("services", "palantarr-plugin-custom-books").is_none());

    // 7. Unmanaged (Helm/GitOps) deployment cannot be overwritten or deleted (409 Conflict).
    fake_k8s.insert(
        "deployments",
        "palantarr-plugin-helm-only",
        json!({ "metadata": { "name": "palantarr-plugin-helm-only", "labels": { "app.kubernetes.io/managed-by": "Helm" } } }),
    );
    let overwrite = image_install("helm-only", "1.0.0", "ghcr.io/palantarr/helm-only:1.0.0");
    assert_eq!(ui.call(Method::POST, "host/install", ADMIN).json(&overwrite).send().await.unwrap().status(), 409);
    assert_eq!(ui.call(Method::DELETE, "host/plugins/helm-only", ADMIN).send().await.unwrap().status(), 409);
}
