//! Server-side OpenTelemetry metrics, HTTP tracing middleware, and audit helpers.
//!
//! All metric labels stay strictly low-cardinality (never user ids, emails,
//! or raw dynamic paths).

use std::{
    sync::OnceLock,
    time::{Duration, Instant},
};

use axum::{
    extract::{MatchedPath, Request},
    http::{HeaderName, HeaderValue},
    middleware::Next,
    response::Response,
};
use opentelemetry::{
    KeyValue, global,
    metrics::{Counter, Gauge, Histogram},
};
use palantarr_doctor::CheckReport;
use palantarr_sdk::telemetry::{TRACE_ID_HEADER, current_trace_id, extract_parent_context};
use tracing::Instrument as _;
use tracing_opentelemetry::OpenTelemetrySpanExt as _;

use crate::registry::Registry;

pub use palantarr_sdk::log::audit;

struct ServerMetrics {
    http_requests: Counter<u64>,
    http_duration: Histogram<f64>,
    plugin_calls: Counter<u64>,
    plugin_duration: Histogram<f64>,
    plugins_live: Gauge<u64>,
    plugin_heartbeat_age: Gauge<f64>,
    store_db_bytes: Gauge<u64>,
    doctor_check_ok: Gauge<u64>,
    policy_denials: Counter<u64>,
}

static METRICS: OnceLock<ServerMetrics> = OnceLock::new();

fn metrics() -> &'static ServerMetrics {
    METRICS.get_or_init(|| {
        let meter = global::meter("palantarr-server");
        ServerMetrics {
            http_requests: meter
                .u64_counter("palantarr_http_requests_total")
                .with_description("Total HTTP requests handled by palantarr-server")
                .build(),
            http_duration: meter
                .f64_histogram("palantarr_http_request_duration_seconds")
                .with_description("HTTP request latency in seconds")
                .with_unit("s")
                .build(),
            plugin_calls: meter
                .u64_counter("palantarr_plugin_calls_total")
                .with_description("Total outbound calls from palantarr-server to plugins")
                .build(),
            plugin_duration: meter
                .f64_histogram("palantarr_plugin_call_duration_seconds")
                .with_description("Outbound plugin call latency in seconds")
                .with_unit("s")
                .build(),
            plugins_live: meter
                .u64_gauge("palantarr_plugins_live")
                .with_description("Number of currently live registered plugins")
                .build(),
            plugin_heartbeat_age: meter
                .f64_gauge("palantarr_plugin_heartbeat_age_seconds")
                .with_description("Seconds since each live plugin last registered")
                .with_unit("s")
                .build(),
            store_db_bytes: meter
                .u64_gauge("palantarr_store_db_bytes")
                .with_description("SQLite database file size in bytes")
                .with_unit("By")
                .build(),
            doctor_check_ok: meter
                .u64_gauge("palantarr_doctor_check_ok")
                .with_description("Doctor check pass state (1 = ok, 0 = failed)")
                .build(),
            policy_denials: meter
                .u64_counter("palantarr_policy_denials_total")
                .with_description("Items hidden by policy evaluation")
                .build(),
        }
    })
}

fn status_class(status: u16) -> &'static str {
    match status {
        100..=199 => "1xx",
        200..=299 => "2xx",
        300..=399 => "3xx",
        400..=499 => "4xx",
        _ => "5xx",
    }
}

/// Axum middleware for the UI and plugin routers: extracts W3C `traceparent`,
/// opens a span keyed by the matched route template, records HTTP rate/error/
/// duration metrics, and attaches `x-trace-id` to the response.
pub async fn http_middleware(side: &'static str, req: Request, next: Next) -> Response {
    let started = Instant::now();
    let method = req.method().as_str().to_owned();
    let route =
        req.extensions().get::<MatchedPath>().map(|p| p.as_str().to_owned()).unwrap_or_else(|| "unmatched".into());
    let parent_cx = extract_parent_context(req.headers());
    let span = tracing::info_span!(
        "http.request",
        otel.name = %format!("{method} {route}"),
        side = %side,
        http.request.method = %method,
        http.route = %route,
        http.response.status_code = tracing::field::Empty,
    );
    let _ = span.set_parent(parent_cx);

    let mut response = next.run(req).instrument(span.clone()).await;
    let status = response.status().as_u16();
    let elapsed = started.elapsed().as_secs_f64();
    span.record("http.response.status_code", status);

    let class = status_class(status);
    let m = metrics();
    let attrs = [
        KeyValue::new("side", side),
        KeyValue::new("method", method),
        KeyValue::new("route", route.clone()),
        KeyValue::new("status_class", class),
    ];
    m.http_requests.add(1, &attrs);
    m.http_duration.record(elapsed, &attrs);

    let _enter = span.enter();
    if status >= 500 {
        let said = response.extensions().get::<crate::api::ErrorSaid>().map_or("", |s| s.0.as_str());
        tracing::warn!(%side, %route, status, error = said, elapsed_ms = (elapsed * 1000.0) as u64, "server error response");
    }
    if let Some(tid) = current_trace_id()
        && let Ok(val) = HeaderValue::from_str(&tid)
    {
        response.headers_mut().insert(HeaderName::from_static(TRACE_ID_HEADER), val);
    }
    response
}

/// The outcome of a plugin call that failed with `e`: `timeout` or `error`.
pub fn failed_call(e: &crate::body::CallFailed) -> &'static str {
    if e.why.kind == palantarr_sdk::FailureKind::TimedOut { "timeout" } else { "error" }
}

/// Records one outbound server -> plugin call (`outcome`: `ok`, `error`,
/// `timeout`, or `unconfigured`).
pub fn record_plugin_call(plugin: &str, capability: &str, outcome: &'static str, duration: Duration) {
    let m = metrics();
    let attrs = [
        KeyValue::new("plugin", plugin.to_owned()),
        KeyValue::new("capability", capability.to_owned()),
        KeyValue::new("outcome", outcome),
    ];
    m.plugin_calls.add(1, &attrs);
    m.plugin_duration.record(duration.as_secs_f64(), &attrs);
}

/// Records policy denials (reason: `"denied"` or `"error"`).
pub fn record_policy_denials(count: u64, reason: &'static str) {
    if count > 0 {
        metrics().policy_denials.add(count, &[KeyValue::new("reason", reason)]);
    }
}

/// Records the pass/fail state of a Doctor check.
pub fn record_doctor_check(check: &CheckReport) {
    let severity = match check.severity {
        palantarr_doctor::Severity::Critical => "critical",
        palantarr_doctor::Severity::Warning => "warning",
    };
    metrics()
        .doctor_check_ok
        .record(u64::from(check.ok), &[KeyValue::new("check", check.id.clone()), KeyValue::new("severity", severity)]);
}

/// Records live plugin count and heartbeat ages.
pub fn record_registry_snapshot(registry: &Registry) {
    let m = metrics();
    let live = registry.live();
    m.plugins_live.record(live.len() as u64, &[]);
    for p in &live {
        m.plugin_heartbeat_age
            .record(p.last_seen.elapsed().as_secs_f64(), &[KeyValue::new("plugin", p.manifest.id.clone())]);
    }
}

/// Records the SQLite database file size when backed by disk.
pub fn record_store_size(store: &palantarr_store::Store) {
    if let Some(bytes) = store.db_size_bytes() {
        metrics().store_db_bytes.record(bytes, &[]);
    }
}

/// The label a call asking a plugin for `service` is counted under: the
/// capability's own name when the plugin's manifest offers it, so the
/// labels are the names registered manifests offer; `other` when not.
pub fn capability_label(manifest: &palantarr_sdk::Manifest, service: &str) -> String {
    if manifest.offers(service) { service } else { "other" }.to_owned()
}

/// The label a call to one of a plugin's contract paths (`datasets/{id}`,
/// `open/{viewer}`) is counted under: its first segment, `other` for none.
/// The server builds these paths, so their first segments are few.
pub fn path_label(path: &str) -> String {
    let segment = path.trim_start_matches('/').split(['/', '?']).next().unwrap_or("");
    if segment.is_empty() { "other" } else { segment }.to_owned()
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::{Manifest, OfferedCapability};

    use super::{capability_label, path_label};

    #[test]
    fn a_capability_call_is_counted_by_the_name_its_plugin_offers() {
        let offers = ["progress", "queue", "assets", "request.status"];
        let m = Manifest {
            offers: offers.map(|c| OfferedCapability { capability: c.into(), ..Default::default() }).to_vec(),
            ..Default::default()
        };
        for service in offers {
            assert_eq!(capability_label(&m, service), service);
        }
        assert_eq!(capability_label(&m, "library"), "other", "not one it offers");
        assert_eq!(capability_label(&m, ""), "other");
    }

    #[test]
    fn a_contract_path_is_counted_by_its_first_segment() {
        for (path, label) in [
            ("datasets/abc", "datasets"),
            ("/fills/stat", "fills"),
            ("settings/test/key", "settings"),
            ("open/reader?item=1", "open"),
            ("", "other"),
            ("/", "other"),
        ] {
            assert_eq!(path_label(path), label, "{path:?}");
        }
    }
}
