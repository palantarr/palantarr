//! Integration tests for observability:
//! - W3C `traceparent` propagation from client -> server -> plugin -> server
//!   (and `x-trace-id` echoed back on responses),
//! - Client error reporting carrying `trace_id`,
//! - Audit log emission + secret redaction on admin writes,
//! - Doctor `observability` reachability check when `OTEL_EXPORTER_OTLP_ENDPOINT`
//!   is configured.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::{Router, routing::get};
use palantarr_sdk::{
    CalendarEntry, CalendarQuery, Manifest, MediaType, OfferedCapability, Setting, SettingKind,
    runtime::{Plugin, PluginError, host},
    service,
};
use serde_json::json;

struct TraceEchoPlugin {
    seen_traces: Arc<Mutex<Vec<String>>>,
}

#[async_trait]
impl Plugin for TraceEchoPlugin {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "trace-echo".into(),
            name: "Trace echo".into(),
            version: "1.0.0".into(),
            media_types: vec![MediaType::new("thing", "Things")],
            offers: vec![OfferedCapability::new(service::CALENDAR)],
            settings: vec![Setting::new("apiKey", "API key", SettingKind::Secret)],
            ..Default::default()
        }
    }

    async fn calendar(&self, _q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        if let Some(tid) = palantarr_sdk::telemetry::current_trace_id() {
            self.seen_traces.lock().unwrap().push(tid);
        }
        // Callback into the server's plugin API to verify plugin -> server propagation.
        if let Some(h) = host() {
            let _ = h.media_types().await;
        }
        Ok(vec![])
    }
}

#[tokio::test]
async fn w3c_traceparent_propagates_across_server_and_plugin_and_echoes_trace_id() {
    let _guard = palantarr_sdk::telemetry::init("palantarr-test", palantarr_server::log::recent());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let server = common::Server::start(None, false).await;
    assert!(server.register(TraceEchoPlugin { seen_traces: seen.clone() }, None).await.status().is_success());

    let trace_id = "0af7651916cd43dd8448eb211c80319c";
    let traceparent = format!("00-{trace_id}-b7ad6b7169203331-01");

    let http = reqwest::Client::new();
    let resp =
        http.get(format!("{}/api/v1/calendar", server.ui)).header("traceparent", &traceparent).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    assert_eq!(
        resp.headers().get("x-trace-id").and_then(|v| v.to_str().ok()),
        Some(trace_id),
        "server response must echo the active W3C trace id"
    );

    let recorded = seen.lock().unwrap().clone();
    assert!(
        recorded.iter().any(|t| t == trace_id),
        "plugin must receive the exact W3C trace id from server fan-out, got {recorded:?}"
    );

    // Client error endpoint accepts trace_id and returns 204.
    let err_resp = http
        .post(format!("{}/api/v1/client-error", server.ui))
        .header("traceparent", &traceparent)
        .json(&json!({
            "message": "render boom",
            "stack": "at app.js:1",
            "url": "#home",
            "trace_id": trace_id,
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(err_resp.status(), 204);
}

#[tokio::test]
async fn admin_actions_emit_audit_logs_and_never_leak_stored_secrets() {
    let captured = common::Logged::here();

    let sealer = palantarr_server::secrets::Sealer::from_key(&"s".repeat(32)).unwrap();
    let state = palantarr_server::api::AppState::new(
        palantarr_server::registry::Registry::new(),
        palantarr_store::Store::in_memory().await.unwrap(),
        None,
        false,
    )
    .with_sealer(sealer);
    let server = common::Server {
        ui: common::spawn(palantarr_server::api::router(state.clone())).await,
        plugins: common::spawn(palantarr_server::api::plugin_router(state)).await,
    };
    assert!(server.register(TraceEchoPlugin { seen_traces: Default::default() }, None).await.status().is_success());

    let http = reqwest::Client::new();
    let secret = "super-sensitive-api-key-98765";
    let resp = http
        .put(format!("{}/api/v1/plugins/trace-echo/settings", server.ui))
        .json(&json!({ "values": { "apiKey": secret } }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);

    // Also trigger an provider order audit event.
    let resp = http.put(format!("{}/api/v1/providers/artwork", server.ui)).json(&json!([])).send().await.unwrap();
    assert_eq!(resp.status(), 200);

    let logs = captured.text();
    assert!(!logs.contains(secret), "secret value leaked into server logs: {logs}");
    assert!(
        logs.contains("\"target\":\"audit\"") && logs.contains("plugin.settings"),
        "expected plugin.settings audit record in logs: {logs}"
    );
    assert!(logs.contains("\"providers\""), "expected a providers audit record in logs: {logs}");
}

#[tokio::test]
async fn doctor_observability_check_reflects_otlp_endpoint_reachability() {
    let server = common::Server::start(None, false).await;
    let http = reqwest::Client::new();

    // Unset: no observability check registered.
    unsafe { std::env::remove_var("OTEL_EXPORTER_OTLP_ENDPOINT") };
    let report = common::lines(http.get(format!("{}/api/v1/doctor", server.ui)).send().await.unwrap()).await;
    let checks = &report;
    assert!(
        !checks.iter().any(|c| c["id"] == "observability"),
        "unexpected observability check when unset: {checks:?}"
    );

    // Reachable local OTLP stub: check passes.
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let stub = tokio::spawn(async move {
        let app = Router::new().route("/", get(|| async { "ok" }));
        let _ = axum::serve(listener, app).await;
    });
    unsafe { std::env::set_var("OTEL_EXPORTER_OTLP_ENDPOINT", format!("http://{addr}")) };
    let report = common::lines(http.get(format!("{}/api/v1/doctor", server.ui)).send().await.unwrap()).await;
    let obs = report.iter().find(|c| c["id"] == "observability").expect("obs check");
    assert_eq!(obs["ok"], true, "reachable OTLP endpoint must pass: {obs}");
    assert_eq!(obs["severity"], "warning");
    stub.abort();

    // Unreachable endpoint (closed port): check fails with warning severity.
    let closed = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let closed_addr = closed.local_addr().unwrap();
    drop(closed);
    unsafe { std::env::set_var("OTEL_EXPORTER_OTLP_ENDPOINT", format!("http://{closed_addr}")) };
    let report = common::lines(http.get(format!("{}/api/v1/doctor", server.ui)).send().await.unwrap()).await;
    let obs = report.iter().find(|c| c["id"] == "observability").expect("obs check");
    assert_eq!(obs["ok"], false, "unreachable OTLP endpoint must fail: {obs}");
    assert_eq!(obs["severity"], "warning");
    unsafe { std::env::remove_var("OTEL_EXPORTER_OTLP_ENDPOINT") };
}
