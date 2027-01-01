//! The opt-in in-cluster Kubernetes plugin installer through the server's
//! HTTP API: RBAC, the Doctor, installs and uninstalls against a fake
//! Kubernetes API.

// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

mod common;

use palantarr_sdk::{HostInstallRequest, HostMode, HostStatus};
use palantarr_server::testing::{self as k8s, FakeK8s, spawn_fake_k8s};
use palantarr_server::{
    api::{AppState, plugin_router, router},
    k8s_installer::PluginPods,
    plugin_tokens::PluginTokens,
    registry::Registry,
};
use palantarr_store::Store;
use serde_json::json;

#[tokio::test]
async fn k8s_installer_enforces_rbac_reports_doctor_installs_and_uninstalls() {
    let fake_k8s = FakeK8s::default();
    let api_url = spawn_fake_k8s(fake_k8s.clone()).await;

    let store = Store::in_memory().await.unwrap();
    let registry = Registry::new();
    let k8s = k8s::installer(api_url, registry.clone(), store.clone());

    let state = AppState::new(registry, store, None, true)
        .with_login_secret(common::LOGIN_SECRET)
        .with_admins(vec!["admin@example.com".into()])
        .with_k8s_installer(Some(k8s));

    let ui = common::spawn(router(state.clone())).await;
    let _plugins = common::spawn(plugin_router(state.clone())).await;
    let http = reqwest::Client::new();
    let as_admin = |r: reqwest::RequestBuilder| r.header("X-Auth-Request-Email", "admin@example.com");
    let as_user = |r: reqwest::RequestBuilder| r.header("X-Auth-Request-Email", "user@example.com");

    // Register both users via /me so RBAC knows admin vs user.
    as_admin(http.get(format!("{ui}/api/v1/me"))).send().await.unwrap();
    as_user(http.get(format!("{ui}/api/v1/me"))).send().await.unwrap();

    // 1. `/api/v1/host` reports Kubernetes mode.
    let status: HostStatus = as_user(http.get(format!("{ui}/api/v1/host"))).send().await.unwrap().json().await.unwrap();
    assert!(status.enabled);
    assert_eq!(status.mode, HostMode::Kubernetes);
    assert!(status.plugins.is_empty());

    // 2. Doctor's `plugin-host` check reports Kubernetes installer healthy with 0 managed pods.
    let doc = common::lines(as_admin(http.get(format!("{ui}/api/v1/doctor"))).send().await.unwrap()).await;
    let host_check = doc.iter().find(|c| c["id"] == "plugin-host").unwrap();
    assert_eq!(host_check["ok"], true);
    assert!(host_check["message"].as_str().unwrap().contains("Kubernetes installer"));
    assert!(host_check["message"].as_str().unwrap().contains("no managed pods"));

    // 3. RBAC: a regular user can't install or uninstall.
    let raw_req = an_install("1.2.3");
    assert_eq!(
        as_user(http.post(format!("{ui}/api/v1/host/install"))).json(&raw_req).send().await.unwrap().status(),
        reqwest::StatusCode::FORBIDDEN
    );
    assert_eq!(
        as_user(http.delete(format!("{ui}/api/v1/host/plugins/custom-books"))).send().await.unwrap().status(),
        reqwest::StatusCode::FORBIDDEN
    );

    // 4. An admin installs it, approving one of the permissions it asks for:
    // a Deployment and a Service, and the approval kept.
    let approving = HostInstallRequest { approve: vec!["acts-with.manage_users".into()], ..raw_req.clone() };
    let resp = as_admin(http.post(format!("{ui}/api/v1/host/install"))).json(&approving).send().await.unwrap();
    assert_eq!(resp.status(), reqwest::StatusCode::OK, "install failed: {}", resp.text().await.unwrap_or_default());

    let dep = fake_k8s.get("deployments", "palantarr-plugin-custom-books").unwrap();
    assert_eq!(
        dep["spec"]["template"]["spec"]["containers"][0]["image"],
        "ghcr.io/palantarr/images/palantarr-plugin-custom-books:1.2.3"
    );
    let env = dep["spec"]["template"]["spec"]["containers"][0]["env"].as_array().unwrap();
    assert!(env.iter().any(|e| e["name"] == "PALANTARR_INSTALL_SOURCE" && e["value"] == "kubernetes"));
    assert!(env.iter().any(|e| e["name"] == "PALANTARR_PLUGIN_TOKEN"
        && e["valueFrom"]["secretKeyRef"]["name"] == "palantarr-plugin-custom-books"));
    // Every object of the chart's plugin pod, filled in for it.
    assert_eq!(dep["metadata"]["labels"]["palantarr.io/plugin"], "custom-books");
    assert_eq!(dep["metadata"]["annotations"]["palantarr.dev/plugin-version"], "1.2.3");
    assert!(fake_k8s.get("services", "palantarr-plugin-custom-books").is_some());
    let policy = fake_k8s.get("networkpolicies", "palantarr-plugin-custom-books").unwrap();
    assert_eq!(policy["spec"]["podSelector"]["matchLabels"]["palantarr.io/plugin"], "custom-books");
    // It registers from its Service, as the pod says.
    assert_eq!(
        state.registry.recalled("custom-books").as_deref(),
        Some("http://palantarr-plugin-custom-books.palantarr.svc:8080")
    );
    assert_eq!(state.store.capability_grant("custom-books", "acts-with.manage_users").await.unwrap(), Some(true));
    assert_eq!(state.store.capability_grant("custom-books", "acts-with.manage_plugins").await.unwrap(), None);

    // 5. Doctor now reports 1 managed pod.
    let doc = common::lines(as_admin(http.get(format!("{ui}/api/v1/doctor"))).send().await.unwrap()).await;
    let host_check = doc.iter().find(|c| c["id"] == "plugin-host").unwrap();
    assert_eq!(host_check["ok"], true);
    assert!(host_check["message"].as_str().unwrap().contains("1 managed pod"));

    // 6. An admin uninstalls it: all of it deleted.
    let del = as_admin(http.delete(format!("{ui}/api/v1/host/plugins/custom-books"))).send().await.unwrap();
    assert_eq!(del.status(), reqwest::StatusCode::OK);
    for plural in ["secrets", "deployments", "services", "networkpolicies"] {
        assert!(fake_k8s.get(plural, "palantarr-plugin-custom-books").is_none(), "{plural} left");
    }

    // 7. Unmanaged (Helm/GitOps) deployment cannot be overwritten or deleted (409 Conflict).
    fake_k8s.insert(
        "deployments",
        "palantarr-plugin-helm-only",
        json!({ "metadata": { "name": "palantarr-plugin-helm-only", "labels": { "app.kubernetes.io/managed-by": "Helm" } } }),
    );
    let overwrite = HostInstallRequest {
        version: Some("1.0.0".into()),
        require_signature: Some(false),
        ..HostInstallRequest::image("helm-only", "ghcr.io/palantarr/helm-only:1.0.0")
    };
    assert_eq!(
        as_admin(http.post(format!("{ui}/api/v1/host/install"))).json(&overwrite).send().await.unwrap().status(),
        reqwest::StatusCode::CONFLICT
    );
    assert_eq!(
        as_admin(http.delete(format!("{ui}/api/v1/host/plugins/helm-only"))).send().await.unwrap().status(),
        reqwest::StatusCode::CONFLICT
    );
}

#[tokio::test]
async fn an_installed_id_is_its_pods_alone_before_it_first_registers() {
    use axum::{Json, Router, routing::get};

    let fake_k8s = FakeK8s::default();
    let api_url = spawn_fake_k8s(fake_k8s.clone()).await;
    let store = Store::in_memory().await.unwrap();
    let registry = Registry::new();
    let k8s = k8s::installer(api_url, registry.clone(), store.clone());
    let state = AppState::new(registry, store, None, false).with_k8s_installer(Some(k8s));
    let ui = common::spawn(router(state.clone())).await;
    let plugins = common::spawn(plugin_router(state.clone())).await;
    let http = reqwest::Client::new();

    let req = an_install("1.2.3");
    assert!(http.post(format!("{ui}/api/v1/host/install")).json(&req).send().await.unwrap().status().is_success());

    // Another pod holding the plugin token claims the id first, from its own URL.
    let impostor = Router::new().route(
        "/v1/manifest",
        get(|| async {
            Json(json!({"id": "custom-books", "name": "x", "version": "0", "api_version": "v1", "media_types": []}))
        }),
    );
    let at = common::spawn(impostor).await;
    let resp = http.post(format!("{plugins}/api/v1/plugins")).json(&json!({ "url": at })).send().await.unwrap();
    assert_eq!(resp.status(), 409, "{}", resp.text().await.unwrap());
}

#[tokio::test]
async fn an_uninstall_that_cant_forget_the_plugin_says_so() {
    // Its approvals and secrets would outlive the pod, for the next plugin
    // registering under its id: an uninstall that leaves them isn't done.
    let fake_k8s = FakeK8s::default();
    let api_url = spawn_fake_k8s(fake_k8s.clone()).await;
    let store = Store::in_memory().await.unwrap();
    let k8s = k8s::installer(api_url, Registry::new(), store.clone());
    let req = an_install("1.2.3");
    k8s.install(req).await.unwrap();

    store.close().await;
    let err = k8s.uninstall("custom-books").await.unwrap_err();
    assert!(err.to_string().contains("not all of it was removed"), "{err}");
    assert!(fake_k8s.get("deployments", "palantarr-plugin-custom-books").is_none());
}

fn an_install(version: &str) -> HostInstallRequest {
    HostInstallRequest {
        version: Some(version.into()),
        require_signature: Some(false),
        ..HostInstallRequest::image(
            "custom-books",
            format!("ghcr.io/palantarr/images/palantarr-plugin-custom-books:{version}"),
        )
    }
}

#[tokio::test]
async fn installed_again_its_own_objects_are_updated_in_place() {
    let fake_k8s = FakeK8s::default();
    let api_url = spawn_fake_k8s(fake_k8s.clone()).await;
    let k8s = k8s::installer(api_url, Registry::new(), Store::in_memory().await.unwrap());
    k8s.install(an_install("1.2.3")).await.unwrap();
    k8s.install(an_install("1.3.0")).await.unwrap();
    let dep = fake_k8s.get("deployments", "palantarr-plugin-custom-books").unwrap();
    assert_eq!(dep["metadata"]["annotations"]["palantarr.dev/plugin-version"], "1.3.0");
    assert_eq!(
        dep["spec"]["template"]["spec"]["containers"][0]["image"],
        "ghcr.io/palantarr/images/palantarr-plugin-custom-books:1.3.0"
    );
}

#[tokio::test]
async fn each_pod_reads_its_own_token_from_a_secret_beside_it() {
    // The installer can't read Secrets (its Role), only make and replace its own.
    let fake_k8s = FakeK8s::default();
    let api_url = spawn_fake_k8s(fake_k8s.clone()).await;
    let k8s = k8s::installer(api_url, Registry::new(), Store::in_memory().await.unwrap());
    let token = PluginTokens::new(k8s::PLUGIN_TOKEN_KEY).token("custom-books");

    k8s.install(an_install("1.2.3")).await.unwrap();
    let secret = fake_k8s.get("secrets", "palantarr-plugin-custom-books").unwrap();
    assert_eq!(secret["stringData"]["plugin-token"], token.as_str());
    assert_eq!(secret["metadata"]["labels"]["palantarr.dev/managed-by"], "kubernetes-installer");
    let dep = fake_k8s.get("deployments", "palantarr-plugin-custom-books").unwrap();
    let env = dep["spec"]["template"]["spec"]["containers"][0]["env"].as_array().unwrap();
    let from = &env.iter().find(|e| e["name"] == "PALANTARR_PLUGIN_TOKEN").unwrap()["valueFrom"]["secretKeyRef"];
    assert_eq!(from["name"], "palantarr-plugin-custom-books");
    assert_eq!(from["key"], "plugin-token");

    // Installed again, it's replaced; uninstalled, it's gone.
    fake_k8s.insert("secrets", "palantarr-plugin-custom-books", json!({ "stale": true }));
    k8s.install(an_install("1.3.0")).await.unwrap();
    assert_eq!(
        fake_k8s.get("secrets", "palantarr-plugin-custom-books").unwrap()["stringData"]["plugin-token"],
        token.as_str()
    );
    assert!(k8s.uninstall("custom-books").await.unwrap());
    assert!(fake_k8s.get("secrets", "palantarr-plugin-custom-books").is_none());
}

/// A Kubernetes API answering a Deployment's read, create and update as
/// given: `(status, body)` each.
async fn answering(read: (u16, &'static str), create: u16, update: u16) -> String {
    use palantarr_sdk::testing::{Answer, Upstream};
    let api = Upstream::start(move |asked| match asked.method.as_str() {
        "GET" => Answer::text("application/json", read.1).with_status(read.0),
        "POST" => Answer::text("text/plain", "create refused").with_status(create),
        "PATCH" => Answer::text("text/plain", "update refused").with_status(update),
        _ => Answer::status(405),
    })
    .await;
    api.url().to_owned()
}

#[tokio::test]
async fn an_install_the_kubernetes_api_refuses_says_where_it_stopped() {
    let managed = r#"{"metadata":{"labels":{"palantarr.dev/managed-by":"kubernetes-installer"}}}"#;
    for (read, create, update, said) in [
        ((500, "api down"), 201, 200, "failed to inspect Deployment: 500 Internal Server Error api down"),
        // Its token's Secret first.
        ((404, ""), 422, 200, "failed to create Secret: 422 Unprocessable Entity create refused"),
        ((200, managed), 201, 409, "failed to update Deployment: 409 Conflict update refused"),
        ((200, "not json"), 201, 200, "error decoding response body"),
    ] {
        let api_url = answering(read, create, update).await;
        let k8s = k8s::installer(api_url, Registry::new(), Store::in_memory().await.unwrap());
        let err = k8s.install(an_install("1.2.3")).await.unwrap_err();
        assert!(err.to_string().contains(said), "{read:?} {create} {update}: {err}");
    }

    let k8s = k8s::installer("http://127.0.0.1:1".into(), Registry::new(), Store::in_memory().await.unwrap());
    assert!(k8s.install(an_install("1.2.3")).await.is_err(), "the API unreachable");
}

#[tokio::test]
async fn a_status_the_kubernetes_api_doesnt_give_is_a_failure_not_none_installed() {
    let api_url = answering((500, "api down"), 201, 200).await;
    let k8s = k8s::installer(api_url, Registry::new(), Store::in_memory().await.unwrap());
    let state =
        AppState::new(Registry::new(), Store::in_memory().await.unwrap(), None, false).with_k8s_installer(Some(k8s));
    let ui = common::spawn(router(state)).await;
    let resp = reqwest::get(format!("{ui}/api/v1/host")).await.unwrap();
    assert_eq!(resp.status(), reqwest::StatusCode::BAD_GATEWAY);
    let body = resp.text().await.unwrap();
    assert!(body.contains("api down"), "{body}");
}

#[tokio::test]
async fn restored_onto_a_new_cluster_its_installed_plugins_are_deployed_again() {
    let store = Store::in_memory().await.unwrap();
    let old = FakeK8s::default();
    let at = spawn_fake_k8s(old.clone()).await;
    let k8s = k8s::installer(at, Registry::new(), store.clone());
    k8s.install(an_install("1.2.3")).await.unwrap();
    let gone = HostInstallRequest { id: "gone".into(), ..an_install("1.0.0") };
    k8s.install(gone).await.unwrap();
    assert!(k8s.uninstall("gone").await.unwrap());

    // The store, restored beside a cluster that has none of them.
    let new = FakeK8s::default();
    let registry = Registry::new();
    let k8s = k8s::installer(spawn_fake_k8s(new.clone()).await, registry.clone(), store.clone());
    assert!(k8s.restore().await.is_empty());
    let dep = new.get("deployments", "palantarr-plugin-custom-books").expect("deployed again");
    assert_eq!(
        dep["spec"]["template"]["spec"]["containers"][0]["image"],
        "ghcr.io/palantarr/images/palantarr-plugin-custom-books:1.2.3"
    );
    assert_eq!(dep["metadata"]["annotations"]["palantarr.dev/plugin-version"], "1.2.3");
    assert!(new.get("secrets", "palantarr-plugin-custom-books").is_some(), "its token");
    assert!(registry.recalled("custom-books").is_some(), "bound to its pod");
    assert!(new.get("deployments", "palantarr-plugin-gone").is_none(), "uninstalled, forgotten");

    // A pod already there is left as it is.
    new.insert(
        "deployments",
        "palantarr-plugin-custom-books",
        json!({ "metadata": { "labels": {
        "palantarr.dev/managed-by": "kubernetes-installer", "palantarr.io/plugin": "custom-books" } } }),
    );
    assert!(k8s.restore().await.is_empty());
    assert!(new.get("deployments", "palantarr-plugin-custom-books").unwrap()["spec"].is_null());
}

#[tokio::test]
async fn a_restored_plugin_keeps_its_verified_signature_and_strict_checks_refuse_one_without() {
    use palantarr_server::{
        k8s_installer::{K8sInstaller, K8sInstallerConfig},
        signing::SignaturePolicy,
    };
    use palantarr_store::pod_plugins::PodPlugin;

    let store = Store::in_memory().await.unwrap();
    let digest = format!("sha256:{}", "a".repeat(64));
    let signed = PodPlugin {
        id: "signed".into(),
        image: format!("ghcr.io/palantarr/images/palantarr-plugin-signed:1.0.0@{digest}"),
        version: "1.0.0".into(),
    };
    store.record_pod_plugin(&signed).await.unwrap();
    let signer =
        palantarr_store::plugin_trust::SignedBy { issuer: "issuer", identity: "identity", ..Default::default() };
    store.record_plugin_signature("signed", Some(&signer), Some(&digest)).await.unwrap();
    let unsigned = PodPlugin {
        id: "unsigned".into(),
        image: "ghcr.io/palantarr/images/palantarr-plugin-unsigned:1.0.0".into(),
        version: "1.0.0".into(),
    };
    store.record_pod_plugin(&unsigned).await.unwrap();
    store.record_plugin_signature("unsigned", None, None).await.unwrap();

    let cluster = FakeK8s::default();
    let k8s = K8sInstaller::new(
        K8sInstallerConfig {
            enabled: true,
            namespace: "palantarr".into(),
            pods: PluginPods { any: k8s::pod(), ..PluginPods::default() },
            api_url: Some(spawn_fake_k8s(cluster.clone()).await),
            bearer_token: None,
            ca_cert_pem: None,
            sig_policy: SignaturePolicy::Strict,
        },
        Registry::new(),
        store.clone(),
        PluginTokens::new(k8s::PLUGIN_TOKEN_KEY),
    )
    .unwrap();
    let failed = k8s.restore().await;
    assert_eq!(failed.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(), ["unsigned"], "{failed:?}");
    assert!(failed[0].1.contains("installed unverified"), "{failed:?}");
    let dep = cluster.get("deployments", "palantarr-plugin-signed").expect("deployed, unverified again");
    assert_eq!(dep["spec"]["template"]["spec"]["containers"][0]["image"], signed.image.as_str());
    assert!(cluster.get("deployments", "palantarr-plugin-unsigned").is_none());
    let trust = store.plugin_trust("signed").await.unwrap().unwrap();
    assert_eq!((trust.signed, trust.digest.as_deref()), (true, Some(digest.as_str())));
}

#[tokio::test]
async fn a_signed_install_with_no_version_is_held_to_one_or_refused() {
    // Its version is the one it's recorded at: with none stated or tagged,
    // there's nothing for its signature to bind, and nothing is deployed.
    let fake_k8s = FakeK8s::default();
    let k8s =
        k8s::installer(spawn_fake_k8s(fake_k8s.clone()).await, Registry::new(), Store::in_memory().await.unwrap());
    let digest = format!("sha256:{}", "a".repeat(64));
    let req = HostInstallRequest {
        signer: Some(palantarr_sdk::ExpectedSigner::new("https://issuer.example", "https://ci.example/*")),
        require_signature: Some(true),
        ..HostInstallRequest::image(
            "custom-books",
            format!("ghcr.io/palantarr/images/palantarr-plugin-custom-books@{digest}"),
        )
    };
    let err = k8s.install(req).await.unwrap_err().to_string();
    assert!(err.contains("names no version"), "{err}");
    assert!(fake_k8s.get("deployments", "palantarr-plugin-custom-books").is_none());
}

/// A refusal whose reason breaks off says so, not that there was none.
#[tokio::test]
async fn a_refusal_cut_short_says_its_reason_didnt_come() {
    use std::io::{BufRead as _, BufReader, Write as _};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let api_url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut asked = BufReader::new(stream.try_clone().unwrap()).lines();
            assert!(asked.by_ref().map_while(Result::ok).any(|l| l.is_empty()));
            stream.write_all(b"HTTP/1.1 403 Forbidden\r\ncontent-length: 99\r\n\r\nsecrets is").unwrap();
        }
    });
    let k8s = k8s::installer(api_url, Registry::new(), Store::in_memory().await.unwrap());
    let said = k8s.install(an_install("1.2.3")).await.unwrap_err().to_string();
    assert!(said.contains("403 Forbidden") && said.contains("its reason was cut short"), "{said}");
}

/// The plain pod, and `known`'s own with a folder, shared memory and a limit.
fn pods() -> PluginPods {
    let mut own = k8s::pod();
    let spec = &mut own[1]["spec"]["template"]["spec"];
    spec["volumes"] = json!([
        { "name": "shared-memory", "emptyDir": { "medium": "Memory", "sizeLimit": "512Mi" } },
        { "name": "writable-0", "emptyDir": { "sizeLimit": "1Gi" } },
    ]);
    spec["securityContext"] = json!({ "supplementalGroups": [44] });
    spec["containers"][0]["volumeMounts"] =
        json!([{ "name": "shared-memory", "mountPath": "/dev/shm" }, { "name": "writable-0", "mountPath": "/tmp" }]);
    spec["containers"][0]["resources"] = json!({ "limits": { "memory": "2Gi" } });
    let media = k8s::pod();
    PluginPods {
        any: k8s::pod(),
        by_id: [("known".to_owned(), own), ("media-only".to_owned(), media)].into(),
        needs: vec!["known".to_owned()],
    }
}

/// What `id`, installed in `cluster`, has of a pod, less its image and
/// environment.
fn pod_of(cluster: &FakeK8s, id: &str) -> serde_json::Value {
    let mut dep = cluster.get("deployments", &format!("palantarr-plugin-{id}")).unwrap();
    let mut spec = dep["spec"]["template"]["spec"].take();
    let container = spec["containers"][0].as_object_mut().unwrap();
    container.remove("image");
    container.remove("env");
    spec
}

fn an_install_of(id: &str) -> HostInstallRequest {
    HostInstallRequest { id: id.into(), ..an_install("1.2.3") }
}

#[tokio::test]
async fn a_plugin_the_deployment_gives_a_pod_gets_it_and_any_other_the_plain_one() {
    let cluster = FakeK8s::default();
    let api_url = spawn_fake_k8s(cluster.clone()).await;
    let k8s = k8s::installer_given(api_url, Store::in_memory().await.unwrap(), pods());
    assert_eq!(k8s.status().await.unwrap().provided_pods, ["known"]);

    k8s.install(an_install_of("known")).await.unwrap();
    let known = pod_of(&cluster, "known");
    assert_eq!(known["volumes"].as_array().unwrap().len(), 2, "{known}");
    assert_eq!(known["containers"][0]["volumeMounts"][1]["mountPath"], "/tmp");
    assert_eq!(known["containers"][0]["resources"]["limits"]["memory"], "2Gi");

    // Named nearly the same is another plugin.
    k8s.install(an_install_of("other")).await.unwrap();
    let plain = pod_of(&cluster, "other");
    assert!(plain.get("volumes").is_none() && plain["containers"][0].get("resources").is_none(), "{plain}");
    for id in ["known-2", "a-known", "knowm", "any", "by-id"] {
        k8s.install(an_install_of(id)).await.unwrap();
        assert_eq!(pod_of(&cluster, id), plain, "{id}");
    }
    for id in ["Known", "known ", "known/", "__ID__", ""] {
        assert!(k8s.install(an_install_of(id)).await.is_err(), "{id:?}");
    }
    assert!(k8s.uninstall("known").await.unwrap());
    assert!(cluster.get("deployments", "palantarr-plugin-known").is_none());
}

#[tokio::test]
async fn installed_again_its_pod_is_what_the_deployment_gives_now_and_nothing_more() {
    let cluster = FakeK8s::default();
    let api_url = spawn_fake_k8s(cluster.clone()).await;
    let store = Store::in_memory().await.unwrap();
    let plain = PluginPods { any: k8s::pod(), ..PluginPods::default() };

    k8s::installer_given(api_url.clone(), store.clone(), pods()).install(an_install_of("known")).await.unwrap();
    let given = pod_of(&cluster, "known");
    k8s::installer_given(api_url.clone(), store.clone(), plain).install(an_install_of("known")).await.unwrap();
    let now = pod_of(&cluster, "known");
    assert!(now.get("volumes").is_none() && now.get("securityContext").is_none(), "{now}");
    k8s::installer_given(api_url, store, pods()).install(an_install_of("known")).await.unwrap();
    assert_eq!(pod_of(&cluster, "known"), given);
}
