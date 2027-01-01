//! For tests: a fake Kubernetes API, keeping any namespaced objects in memory, and an
//! installer against it with a plugin pod like the chart's.

#![allow(clippy::unwrap_used)] // test support: a panic is the failure report

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use crate::{
    k8s_installer::{K8sInstaller, K8sInstallerConfig, PluginPods},
    plugin_tokens::PluginTokens,
    registry::Registry,
};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    routing::get,
};
use palantarr_store::Store;
use serde_json::{Value, json};

/// The key the test installer derives its plugins' tokens from.
pub const PLUGIN_TOKEN_KEY: &str = "test-plugin-token-key";

/// The login secret of test servers behind a login (see [`behind_login`]).
pub const LOGIN_SECRET: &str = "the-tests-login-proxys-own-secret";

/// Makes the data in `dir`, that no server is running on, another version's:
/// the checksum it keeps of the schema that made it, changed.
pub async fn made_by_another_version(dir: &std::path::Path) {
    use sha2::Digest as _;
    // Closed, all of it is in the one file.
    Store::open(dir).await.unwrap().close().await;
    let db = dir.join(palantarr_store::DB_FILE);
    let schema = sha2::Sha384::digest(include_bytes!("../../store/migrations/0001_init.sql"));
    let mut bytes = std::fs::read(&db).unwrap();
    let at = bytes.windows(schema.len()).position(|w| w == schema.as_slice()).expect("the schema's checksum");
    bytes[at] ^= 1;
    std::fs::write(db, bytes).unwrap();
}

/// `router` as the web app passes requests on from behind the login: a
/// request with no login secret of its own gets [`LOGIN_SECRET`].
pub fn behind_login(router: Router) -> Router {
    router.layer(axum::middleware::from_fn(
        |mut req: axum::extract::Request, next: axum::middleware::Next| async move {
            let login = crate::auth::LOGIN_HEADER;
            if !req.headers().contains_key(login) {
                req.headers_mut().insert(login, axum::http::HeaderValue::from_static(LOGIN_SECRET));
            }
            next.run(req).await
        },
    ))
}

/// `router` behind a login proxy taking the bearer tokens `takes` says it
/// does: anyone else is sent to its sign-in page, as a browser would be.
/// `/app-login` says `app_login`, open, as the web app serves it.
pub fn login_proxy(
    router: Router,
    app_login: Option<Value>,
    takes: impl Fn(&str) -> bool + Send + Sync + 'static,
) -> Router {
    let takes = Arc::new(takes);
    let app = router.route("/oauth2/start", get(|| async { axum::response::Html("<h1>Sign in</h1>") })).layer(
        axum::middleware::from_fn(move |req: axum::extract::Request, next: axum::middleware::Next| {
            let takes = takes.clone();
            async move {
                let sent = req.headers().get("authorization").and_then(|v| v.to_str().ok()).unwrap_or_default();
                let token = sent.strip_prefix("Bearer ").unwrap_or_default();
                if req.uri().path() == "/oauth2/start" || (!token.is_empty() && takes(token)) {
                    return next.run(req).await;
                }
                (StatusCode::FOUND, [("location", "/oauth2/start")]).into_response()
            }
        }),
    );
    app.route("/app-login", get(|| async move { app_login.map(Json).ok_or(StatusCode::NOT_FOUND).into_response() }))
}

/// Objects by their plural (`deployments`), then by name.
#[derive(Clone, Default)]
pub struct FakeK8s {
    objects: Arc<Mutex<BTreeMap<String, BTreeMap<String, Value>>>>,
}

impl FakeK8s {
    pub fn get(&self, plural: &str, name: &str) -> Option<Value> {
        self.objects.lock().unwrap().get(plural)?.get(name).cloned()
    }

    pub fn insert(&self, plural: &str, name: &str, object: Value) {
        self.objects.lock().unwrap().entry(plural.into()).or_default().insert(name.into(), object);
    }

    pub fn clear(&self) {
        self.objects.lock().unwrap().clear();
    }

    fn remove(&self, plural: &str, name: &str) -> bool {
        self.objects.lock().unwrap().get_mut(plural).and_then(|o| o.remove(name)).is_some()
    }

    fn list(&self, plural: &str) -> Vec<Value> {
        self.objects.lock().unwrap().get(plural).map(|o| o.values().cloned().collect()).unwrap_or_default()
    }
}

/// `deployments` and `services` (`/api/v1/...`, `/apis/<group>/v1/...`).
/// As the installer's Role has it, `secrets` can't be read: only created
/// (once: again is a conflict), replaced and deleted.
pub async fn spawn_fake_k8s(state: FakeK8s) -> String {
    async fn list(State(s): State<FakeK8s>, Path(p): Path<Vec<String>>) -> impl IntoResponse {
        Json(json!({ "items": s.list(p.last().unwrap()) }))
    }
    async fn create(
        State(s): State<FakeK8s>,
        Path(p): Path<Vec<String>>,
        Json(body): Json<Value>,
    ) -> impl IntoResponse {
        let body = ready(body);
        let (plural, name) = (p.last().unwrap(), body["metadata"]["name"].as_str().unwrap());
        if s.get(plural, name).is_some() {
            return StatusCode::CONFLICT.into_response();
        }
        s.insert(plural, name, body.clone());
        (StatusCode::CREATED, Json(body)).into_response()
    }
    async fn read(State(s): State<FakeK8s>, Path(p): Path<Vec<String>>) -> impl IntoResponse {
        if p[p.len() - 2] == "secrets" {
            return StatusCode::FORBIDDEN.into_response();
        }
        match s.get(&p[p.len() - 2], &p[p.len() - 1]) {
            Some(v) => (StatusCode::OK, Json(v)).into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        }
    }
    async fn update(
        State(s): State<FakeK8s>,
        Path(p): Path<Vec<String>>,
        Json(body): Json<Value>,
    ) -> impl IntoResponse {
        let body = ready(body);
        s.insert(&p[p.len() - 2], &p[p.len() - 1], body.clone());
        (StatusCode::OK, Json(body))
    }
    /// A merge patch: what it doesn't name is kept, what it names null goes.
    async fn merge(
        State(s): State<FakeK8s>,
        Path(p): Path<Vec<String>>,
        Json(patch): Json<Value>,
    ) -> impl IntoResponse {
        let mut object = s.get(&p[p.len() - 2], &p[p.len() - 1]).unwrap_or_default();
        merged(&mut object, &patch);
        update(State(s), Path(p), Json(object)).await
    }
    fn merged(into: &mut Value, patch: &Value) {
        let Value::Object(patch) = patch else {
            *into = patch.clone();
            return;
        };
        if !into.is_object() {
            *into = json!({});
        }
        for (k, v) in patch {
            if v.is_null() {
                into.as_object_mut().unwrap().remove(k);
            } else {
                merged(&mut into[k], v);
            }
        }
    }
    async fn delete(State(s): State<FakeK8s>, Path(p): Path<Vec<String>>) -> StatusCode {
        if s.remove(&p[p.len() - 2], &p[p.len() - 1]) { StatusCode::OK } else { StatusCode::NOT_FOUND }
    }
    /// A Deployment comes up at once.
    fn ready(mut body: Value) -> Value {
        if body["kind"] == "Deployment" {
            body["status"] = json!({ "readyReplicas": 1 });
        }
        body
    }
    let app = Router::new()
        .route("/api/{v}/namespaces/{ns}/{plural}", get(list).post(create))
        .route("/api/{v}/namespaces/{ns}/{plural}/{name}", get(read).patch(merge).put(update).delete(delete))
        .route("/apis/{group}/{v}/namespaces/{ns}/{plural}", get(list).post(create))
        .route("/apis/{group}/{v}/namespaces/{ns}/{plural}/{name}", get(read).patch(merge).delete(delete))
        .with_state(state);
    palantarr_sdk::testing::serve(app).await
}

/// A plugin pod like the chart renders for the installer: its token in a
/// Secret of its own.
pub fn pod() -> Vec<Value> {
    let labels = json!({
        "app.kubernetes.io/component": "plugin",
        "palantarr.io/plugin": "__ID__",
        "palantarr.dev/managed-by": "kubernetes-installer",
    });
    let selector = json!({ "app.kubernetes.io/component": "plugin", "palantarr.io/plugin": "__ID__" });
    vec![
        json!({
            "apiVersion": "v1", "kind": "Secret", "type": "Opaque",
            "metadata": { "name": "__NAME__", "labels": labels },
            "stringData": { "plugin-token": "__TOKEN__" },
        }),
        json!({
            "apiVersion": "apps/v1", "kind": "Deployment",
            "metadata": { "name": "__NAME__", "labels": labels, "annotations": { "palantarr.dev/plugin-version": "__VERSION__" } },
            "spec": { "replicas": 1, "selector": { "matchLabels": selector }, "template": {
                "metadata": { "labels": labels },
                "spec": { "automountServiceAccountToken": false, "containers": [{
                    "name": "plugin", "image": "__IMAGE__",
                    "env": [
                        { "name": "PALANTARR_PLUGIN_URL", "value": "http://__NAME__.palantarr.svc:8080" },
                        { "name": "PALANTARR_INSTALL_SOURCE", "value": "kubernetes" },
                        { "name": "PALANTARR_PLUGIN_TOKEN", "valueFrom": { "secretKeyRef": { "name": "__NAME__", "key": "plugin-token" } } },
                    ],
                }] },
            } },
        }),
        json!({
            "apiVersion": "v1", "kind": "Service",
            "metadata": { "name": "__NAME__", "labels": labels },
            "spec": { "selector": selector, "ports": [{ "name": "http", "port": 8080, "targetPort": "http" }] },
        }),
        json!({
            "apiVersion": "networking.k8s.io/v1", "kind": "NetworkPolicy",
            "metadata": { "name": "__NAME__", "labels": labels },
            "spec": { "podSelector": { "matchLabels": selector }, "policyTypes": ["Ingress"] },
        }),
    ]
}

/// The installer, in namespace `palantarr` of the fake at `api_url`, its
/// plugins' tokens derived from [`PLUGIN_TOKEN_KEY`].
pub fn installer(api_url: String, registry: Registry, store: Store) -> K8sInstaller {
    installer_checking(api_url, registry, store, crate::signing::SignaturePolicy::Auto)
}

/// [`installer`], given `pods`.
pub fn installer_given(api_url: String, store: Store, pods: PluginPods) -> K8sInstaller {
    installer_with(api_url, Registry::new(), store, crate::signing::SignaturePolicy::Auto, pods)
}

/// [`installer`], checking signatures as `sig_policy` says.
pub fn installer_checking(
    api_url: String,
    registry: Registry,
    store: Store,
    sig_policy: crate::signing::SignaturePolicy,
) -> K8sInstaller {
    installer_with(api_url, registry, store, sig_policy, PluginPods { any: pod(), ..PluginPods::default() })
}

fn installer_with(
    api_url: String,
    registry: Registry,
    store: Store,
    sig_policy: crate::signing::SignaturePolicy,
    pods: PluginPods,
) -> K8sInstaller {
    K8sInstaller::new(
        K8sInstallerConfig {
            enabled: true,
            namespace: "palantarr".into(),
            pods,
            api_url: Some(api_url),
            bearer_token: Some("fake-sa-token".into()),
            ca_cert_pem: None,
            sig_policy,
        },
        registry,
        store,
        PluginTokens::new(PLUGIN_TOKEN_KEY),
    )
    .unwrap()
}
