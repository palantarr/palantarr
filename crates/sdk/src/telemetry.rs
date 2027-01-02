//! Shared OpenTelemetry traces, logs, metrics, W3C `traceparent` propagation
//! and secret redaction for `palantarr-server` and native Rust plugins
//! (records, audit records too: [`crate::log`]).
//!
//! Configured by standard OpenTelemetry environment variables:
//! - `OTEL_EXPORTER_OTLP_ENDPOINT`: when set, exports traces, logs, and metrics
//!   over OTLP/HTTP (e.g. `http://otel-lgtm:4318`). When unset, nothing is
//!   exported and stdout logging behaves normally.
//! - `OTEL_SERVICE_NAME`: overrides the service name passed to [`init`].
//! - `OTEL_RESOURCE_ATTRIBUTES`: additional OTel resource attributes.
//! - `PALANTARR_LOG_FORMAT`: `json` for structured JSON stdout; otherwise
//!   human-readable text.
//! - `RUST_LOG`: log level filter (default `info`; `audit=info` is always on).

use std::{
    fmt,
    io::Write,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use axum::{
    extract::{MatchedPath, Request},
    http::{HeaderMap, HeaderName, HeaderValue},
    middleware::Next,
    response::Response,
};
use opentelemetry::{
    Context, InstrumentationScope, Key, KeyValue, Value as OtelValue, global,
    logs::{AnyValue, LogRecord as _, Logger as _, LoggerProvider as _, Severity},
    trace::{SpanContext, TraceContextExt as _, TracerProvider as _},
};
use opentelemetry_http::{HeaderExtractor, HeaderInjector};
use opentelemetry_otlp::{LogExporter, MetricExporter, SpanExporter};
use opentelemetry_sdk::{
    Resource,
    error::OTelSdkResult,
    logs::{BatchLogProcessor, SdkLoggerProvider},
    metrics::{PeriodicReader, SdkMeterProvider},
    propagation::TraceContextPropagator,
    trace::{BatchSpanProcessor, SdkTracerProvider, Span, SpanData, SpanProcessor},
};
use tracing::{Event, Level, Subscriber, field::Visit};
use tracing_opentelemetry::OpenTelemetrySpanExt as _;
use tracing_subscriber::{
    EnvFilter, Layer,
    field::RecordFields,
    fmt::{FmtContext, FormatEvent, FormatFields, format::Writer},
    layer::{Context as LayerContext, SubscriberExt as _},
    registry::LookupSpan,
    util::SubscriberInitExt as _,
};

use crate::log::{
    REDACTED, is_sensitive_field,
    recent::{Keeping, Recent},
};

/// Response header exposing the active W3C trace id for correlation.
pub const TRACE_ID_HEADER: &str = "x-trace-id";

static INITIALIZED: AtomicBool = AtomicBool::new(false);
static OTLP_ENDPOINT: OnceLock<Option<String>> = OnceLock::new();

/// Configured `OTEL_EXPORTER_OTLP_ENDPOINT`, if non-empty.
pub fn otlp_endpoint() -> Option<String> {
    std::env::var("OTEL_EXPORTER_OTLP_ENDPOINT").ok().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

/// Configured `PALANTARR_LOG_FORMAT` (`"json"` or `"text"`).
pub fn log_format() -> &'static str {
    match std::env::var("PALANTARR_LOG_FORMAT").ok().as_deref().map(str::trim) {
        Some(v) if v.eq_ignore_ascii_case("json") => "json",
        _ => "text",
    }
}

/// Flushes and shuts down OpenTelemetry providers when dropped.
pub struct TelemetryGuard {
    tracer: Option<SdkTracerProvider>,
    meter: Option<SdkMeterProvider>,
    logger: Option<SdkLoggerProvider>,
}

impl Drop for TelemetryGuard {
    fn drop(&mut self) {
        if let Some(logger) = self.logger.take() {
            let _ = logger.shutdown();
        }
        if let Some(meter) = self.meter.take() {
            let _ = meter.shutdown();
        }
        if let Some(tracer) = self.tracer.take() {
            let _ = tracer.shutdown();
        }
    }
}

/// Builds the default `EnvFilter` from `RUST_LOG` (default `info`), keeping the
/// `audit` target enabled at `info` so admin audit records are never silenced.
pub fn env_filter() -> EnvFilter {
    let base = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    match "audit=info".parse() {
        Ok(directive) => base.add_directive(directive),
        Err(_) => base,
    }
}

/// Initializes tracing, redaction, W3C `traceparent` propagation, and optional
/// OTLP/HTTP export for traces, metrics, and logs, and keeps the last of
/// what's logged in `recent`. Safe to call more than once (subsequent calls
/// are no-ops).
pub fn init(default_service_name: &str, recent: Arc<Recent>) -> TelemetryGuard {
    if INITIALIZED.swap(true, Ordering::SeqCst) {
        return TelemetryGuard { tracer: None, meter: None, logger: None };
    }
    global::set_text_map_propagator(TraceContextPropagator::new());

    let service_name = std::env::var("OTEL_SERVICE_NAME")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| default_service_name.to_owned());
    let resource = Resource::builder().with_service_name(service_name).build();
    let endpoint = otlp_endpoint();
    let _ = OTLP_ENDPOINT.set(endpoint.clone());

    let (tracer_provider, meter_provider, logger_provider) = if endpoint.is_some() {
        let tracer = match SpanExporter::builder().with_http().build() {
            Ok(exporter) => {
                let batch = BatchSpanProcessor::builder(exporter).build();
                let provider = SdkTracerProvider::builder()
                    .with_resource(resource.clone())
                    .with_span_processor(RedactingSpanProcessor::new(batch))
                    .build();
                global::set_tracer_provider(provider.clone());
                Some(provider)
            }
            Err(e) => {
                eprintln!("palantarr telemetry: failed to build OTLP span exporter: {e}");
                None
            }
        };
        let meter = match MetricExporter::builder().with_http().build() {
            Ok(exporter) => {
                let reader = PeriodicReader::builder(exporter).with_interval(Duration::from_secs(15)).build();
                let provider = SdkMeterProvider::builder().with_resource(resource.clone()).with_reader(reader).build();
                global::set_meter_provider(provider.clone());
                Some(provider)
            }
            Err(e) => {
                eprintln!("palantarr telemetry: failed to build OTLP metric exporter: {e}");
                None
            }
        };
        let logger = match LogExporter::builder().with_http().build() {
            Ok(exporter) => {
                let processor = BatchLogProcessor::builder(exporter).build();
                Some(SdkLoggerProvider::builder().with_resource(resource).with_log_processor(processor).build())
            }
            Err(e) => {
                eprintln!("palantarr telemetry: failed to build OTLP log exporter: {e}");
                None
            }
        };
        (tracer, meter, logger)
    } else {
        // Lightweight local tracer provider (no exporter, no background thread)
        // so W3C `traceparent` propagation and `x-trace-id` work everywhere.
        let provider = SdkTracerProvider::builder().with_resource(resource).build();
        global::set_tracer_provider(provider.clone());
        (Some(provider), None, None)
    };

    let otel_trace_layer =
        tracer_provider.as_ref().map(|tp| tracing_opentelemetry::layer().with_tracer(tp.tracer("palantarr")));
    let otel_log_layer = logger_provider.as_ref().map(|lp| RedactingOtelLogLayer::new(lp.clone()));

    let use_json = log_format() == "json";
    let text_layer =
        (!use_json).then(|| tracing_subscriber::fmt::layer().fmt_fields(RedactingTextFields).with_target(true));
    let json_layer = use_json
        .then(|| tracing_subscriber::fmt::layer().event_format(RedactingJsonEvent).fmt_fields(RedactingTextFields));

    let _ = tracing_subscriber::registry()
        .with(env_filter())
        .with(text_layer)
        .with(json_layer)
        .with(otel_trace_layer)
        .with(otel_log_layer)
        .with(Keeping(recent))
        .try_init();

    TelemetryGuard { tracer: tracer_provider, meter: meter_provider, logger: logger_provider }
}

// ── W3C traceparent extraction & injection ───────────────────────────

/// Extracts a W3C trace context (`traceparent`/`tracestate`) from HTTP headers.
pub fn extract_parent_context(headers: &HeaderMap) -> Context {
    global::get_text_map_propagator(|p| p.extract(&HeaderExtractor(headers)))
}

/// Active 32-hex W3C trace id on the current tracing span, if valid.
pub fn current_trace_id() -> Option<String> {
    let cx = tracing::Span::current().context();
    let sc = cx.span().span_context().clone();
    sc.is_valid().then(|| sc.trace_id().to_string())
}

/// Injects the current tracing span's W3C `traceparent`/`tracestate` headers
/// into an outbound `reqwest::RequestBuilder`.
pub fn inject_trace_headers(mut req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
    let mut headers = HeaderMap::new();
    inject_into_header_map(&mut headers);
    for (name, value) in headers {
        if let Some(name) = name {
            req = req.header(name, value);
        }
    }
    req
}

/// Injects the current tracing span's W3C `traceparent`/`tracestate` headers
/// into an HTTP [`HeaderMap`].
pub fn inject_into_header_map(headers: &mut HeaderMap) {
    let cx = tracing::Span::current().context();
    global::get_text_map_propagator(|p| p.inject_context(&cx, &mut HeaderInjector(headers)));
}

/// Axum middleware for plugin routers: extracts incoming W3C `traceparent`,
/// creates a span keyed by the matched route template (never the raw path),
/// and attaches `x-trace-id` to the response.
pub async fn plugin_http_trace(plugin_id: String, req: Request, next: Next) -> Response {
    let method = req.method().as_str().to_owned();
    let route = req
        .extensions()
        .get::<MatchedPath>()
        .map(|p| p.as_str().to_owned())
        .unwrap_or_else(|| req.uri().path().to_owned());
    let parent_cx = extract_parent_context(req.headers());
    let span = tracing::info_span!(
        "plugin.http",
        otel.name = %format!("{method} {route}"),
        plugin = %plugin_id,
        http.request.method = %method,
        http.route = %route,
        http.response.status_code = tracing::field::Empty,
    );
    let _ = span.set_parent(parent_cx);
    let mut response = {
        use tracing::Instrument as _;
        next.run(req).instrument(span.clone()).await
    };
    let status = response.status().as_u16();
    span.record("http.response.status_code", status);
    let _enter = span.enter();
    if let Some(tid) = current_trace_id()
        && let Ok(val) = HeaderValue::from_str(&tid)
    {
        response.headers_mut().insert(HeaderName::from_static(TRACE_ID_HEADER), val);
    }
    response
}

// ── Redacting SpanProcessor (OTLP traces) ────────────────────────────

/// Wraps any [`SpanProcessor`] and replaces sensitive span attribute values
/// with [`REDACTED`] before spans are queued for export.
#[derive(Debug)]
pub struct RedactingSpanProcessor<P> {
    next: P,
}

impl<P> RedactingSpanProcessor<P> {
    pub fn new(next: P) -> Self {
        Self { next }
    }
}

fn redact_kv_list(kvs: &mut [KeyValue]) {
    for kv in kvs {
        if is_sensitive_field(kv.key.as_str()) {
            kv.value = OtelValue::from(REDACTED);
        }
    }
}

impl<P: SpanProcessor> SpanProcessor for RedactingSpanProcessor<P> {
    fn on_start(&self, span: &mut Span, cx: &Context) {
        self.next.on_start(span, cx);
    }

    fn on_end(&self, mut span: SpanData) {
        redact_kv_list(&mut span.attributes);
        for ev in &mut span.events.events {
            redact_kv_list(&mut ev.attributes);
        }
        self.next.on_end(span);
    }

    fn force_flush(&self) -> OTelSdkResult {
        self.next.force_flush()
    }

    fn shutdown_with_timeout(&self, timeout: Duration) -> OTelSdkResult {
        self.next.shutdown_with_timeout(timeout)
    }

    fn set_resource(&mut self, resource: &Resource) {
        self.next.set_resource(resource);
    }
}

// ── Redacting OTLP log bridge ────────────────────────────────────────

struct RedactingOtelLogLayer {
    provider: SdkLoggerProvider,
}

impl RedactingOtelLogLayer {
    fn new(provider: SdkLoggerProvider) -> Self {
        Self { provider }
    }
}

fn level_to_severity(level: &Level) -> Severity {
    match *level {
        Level::ERROR => Severity::Error,
        Level::WARN => Severity::Warn,
        Level::INFO => Severity::Info,
        Level::DEBUG => Severity::Debug,
        Level::TRACE => Severity::Trace,
    }
}

struct OtelLogVisitor<'a> {
    record: &'a mut opentelemetry_sdk::logs::SdkLogRecord,
}

impl OtelLogVisitor<'_> {
    /// `field` as an attribute, its value redacted when the name says it's
    /// sensitive.
    fn attribute(&mut self, field: &tracing::field::Field, value: impl Into<AnyValue>) {
        let value = if is_sensitive_field(field.name()) { AnyValue::from(REDACTED) } else { value.into() };
        self.record.add_attribute(Key::new(field.name()), value);
    }
}

impl Visit for OtelLogVisitor<'_> {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn fmt::Debug) {
        if field.name() == "message" {
            self.record.set_body(AnyValue::from(format!("{value:?}")));
        } else {
            self.attribute(field, format!("{value:?}"));
        }
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        if field.name() == "message" {
            self.record.set_body(AnyValue::from(value.to_owned()));
        } else {
            self.attribute(field, value.to_owned());
        }
    }

    fn record_i64(&mut self, field: &tracing::field::Field, value: i64) {
        self.attribute(field, value);
    }

    fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
        match i64::try_from(value) {
            Ok(v) => self.attribute(field, v),
            Err(_) => self.attribute(field, value.to_string()),
        }
    }

    fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
        self.attribute(field, value);
    }

    fn record_f64(&mut self, field: &tracing::field::Field, value: f64) {
        self.attribute(field, value);
    }
}

impl<S> Layer<S> for RedactingOtelLogLayer
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn on_event(&self, event: &Event<'_>, _ctx: LayerContext<'_, S>) {
        let meta = event.metadata();
        let target = meta.target();
        // Prevent recursive logging from OTel/HTTP internals.
        if target.starts_with("opentelemetry") || target.starts_with("hyper") || target.starts_with("reqwest") {
            return;
        }
        let scope = InstrumentationScope::builder(target).build();
        let logger = self.provider.logger_with_scope(scope);
        let mut record = logger.create_log_record();
        let now = std::time::SystemTime::now();
        record.set_timestamp(now);
        record.set_observed_timestamp(now);
        record.set_target(target);
        record.set_severity_number(level_to_severity(meta.level()));
        record.set_severity_text(meta.level().as_str());

        let cx = tracing::Span::current().context();
        let sc: SpanContext = cx.span().span_context().clone();
        if sc.is_valid() {
            record.set_trace_context(sc.trace_id(), sc.span_id(), Some(sc.trace_flags()));
        }

        let mut visitor = OtelLogVisitor { record: &mut record };
        event.record(&mut visitor);
        logger.emit(record);
    }
}

// ── Redacting stdout formatters (text + JSON) ────────────────────────

/// Text field formatter that replaces sensitive field values with [`REDACTED`].
#[derive(Clone, Copy, Debug, Default)]
pub struct RedactingTextFields;

struct RedactingTextVisitor<'a, 'b> {
    writer: &'a mut Writer<'b>,
    is_empty: bool,
    result: fmt::Result,
}

impl RedactingTextVisitor<'_, '_> {
    fn write_field(&mut self, name: &str, value: fmt::Arguments<'_>) {
        if self.result.is_err() {
            return;
        }
        if !self.is_empty {
            self.result = self.writer.write_char(' ');
            if self.result.is_err() {
                return;
            }
        }
        self.is_empty = false;
        // One line each: a value's control characters are escaped, so what a
        // caller sent (a URL, a name) can't write a log line of its own.
        let line = |v: fmt::Arguments<'_>| {
            let mut out = String::new();
            for c in v.to_string().chars() {
                if c.is_control() {
                    out.extend(c.escape_debug());
                } else {
                    out.push(c);
                }
            }
            out
        };
        self.result = if name == "message" {
            self.writer.write_str(&line(value))
        } else if is_sensitive_field(name) {
            write!(self.writer, "{name}={REDACTED}")
        } else {
            write!(self.writer, "{name}={}", line(value))
        };
    }
}

impl Visit for RedactingTextVisitor<'_, '_> {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn fmt::Debug) {
        self.write_field(field.name(), format_args!("{value:?}"));
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        if field.name() == "message" {
            self.write_field("message", format_args!("{value}"));
        } else {
            self.write_field(field.name(), format_args!("{value:?}"));
        }
    }

    fn record_i64(&mut self, field: &tracing::field::Field, value: i64) {
        self.write_field(field.name(), format_args!("{value}"));
    }

    fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
        self.write_field(field.name(), format_args!("{value}"));
    }

    fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
        self.write_field(field.name(), format_args!("{value}"));
    }

    fn record_f64(&mut self, field: &tracing::field::Field, value: f64) {
        self.write_field(field.name(), format_args!("{value}"));
    }
}

impl<'writer> FormatFields<'writer> for RedactingTextFields {
    fn format_fields<R: RecordFields>(&self, mut writer: Writer<'writer>, fields: R) -> fmt::Result {
        let mut visitor = RedactingTextVisitor { writer: &mut writer, is_empty: true, result: Ok(()) };
        fields.record(&mut visitor);
        visitor.result
    }
}

/// JSON event formatter for `PALANTARR_LOG_FORMAT=json`: emits one JSON object
/// per line with timestamp, level, target, optional `trace_id`/`span_id`, and
/// redacted fields.
#[derive(Clone, Copy, Debug, Default)]
pub struct RedactingJsonEvent;

struct JsonFieldVisitor {
    message: Option<String>,
    fields: serde_json::Map<String, serde_json::Value>,
}

impl JsonFieldVisitor {
    fn insert(&mut self, name: &str, value: serde_json::Value) {
        if name == "message" {
            self.message = match value {
                serde_json::Value::String(s) => Some(s),
                other => Some(other.to_string()),
            };
        } else if is_sensitive_field(name) {
            self.fields.insert(name.to_owned(), serde_json::Value::String(REDACTED.to_owned()));
        } else {
            self.fields.insert(name.to_owned(), value);
        }
    }
}

impl Visit for JsonFieldVisitor {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn fmt::Debug) {
        self.insert(field.name(), serde_json::Value::String(format!("{value:?}")));
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        self.insert(field.name(), serde_json::Value::String(value.to_owned()));
    }

    fn record_i64(&mut self, field: &tracing::field::Field, value: i64) {
        self.insert(field.name(), serde_json::Value::from(value));
    }

    fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
        self.insert(field.name(), serde_json::Value::from(value));
    }

    fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
        self.insert(field.name(), serde_json::Value::from(value));
    }

    fn record_f64(&mut self, field: &tracing::field::Field, value: f64) {
        self.insert(field.name(), serde_json::Value::from(value));
    }
}

impl<S, N> FormatEvent<S, N> for RedactingJsonEvent
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(&self, _ctx: &FmtContext<'_, S, N>, mut writer: Writer<'_>, event: &Event<'_>) -> fmt::Result {
        let meta = event.metadata();
        let mut visitor = JsonFieldVisitor { message: None, fields: serde_json::Map::new() };
        event.record(&mut visitor);

        let mut line = serde_json::Map::new();
        line.insert("timestamp".into(), serde_json::Value::String(chrono::Utc::now().to_rfc3339()));
        line.insert("level".into(), serde_json::Value::String(meta.level().as_str().to_owned()));
        line.insert("target".into(), serde_json::Value::String(meta.target().to_owned()));
        if let Some(msg) = visitor.message {
            line.insert("message".into(), serde_json::Value::String(msg));
        }
        let cx = tracing::Span::current().context();
        let sc = cx.span().span_context().clone();
        if sc.is_valid() {
            line.insert("trace_id".into(), serde_json::Value::String(sc.trace_id().to_string()));
            line.insert("span_id".into(), serde_json::Value::String(sc.span_id().to_string()));
        }
        if !visitor.fields.is_empty() {
            line.insert("fields".into(), serde_json::Value::Object(visitor.fields));
        }
        let mut buf = Vec::with_capacity(256);
        let _ = serde_json::to_writer(&mut buf, &serde_json::Value::Object(line));
        let _ = buf.write_all(b"\n");
        let s = String::from_utf8_lossy(&buf);
        writer.write_str(&s)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use opentelemetry::trace::Tracer as _;
    use tracing_subscriber::fmt::MakeWriter;

    use super::*;

    #[derive(Clone, Default)]
    struct BufWriter(Arc<Mutex<Vec<u8>>>);

    impl Write for BufWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> MakeWriter<'a> for BufWriter {
        type Writer = BufWriter;
        fn make_writer(&'a self) -> Self::Writer {
            self.clone()
        }
    }

    #[derive(Debug, Default)]
    struct CaptureSpanProcessor {
        spans: Arc<Mutex<Vec<SpanData>>>,
    }

    impl SpanProcessor for CaptureSpanProcessor {
        fn on_start(&self, _span: &mut Span, _cx: &Context) {}
        fn on_end(&self, span: SpanData) {
            self.spans.lock().unwrap().push(span);
        }
        fn force_flush(&self) -> OTelSdkResult {
            Ok(())
        }
        fn shutdown_with_timeout(&self, _timeout: Duration) -> OTelSdkResult {
            Ok(())
        }
    }

    #[test]
    fn a_text_log_field_cant_write_a_line_of_its_own() {
        let buf = BufWriter::default();
        let sub = tracing_subscriber::registry().with(
            tracing_subscriber::fmt::layer().with_writer(buf.clone()).with_ansi(false).fmt_fields(RedactingTextFields),
        );
        let url = "http://x\n2026-01-01T00:00:00Z  INFO forged: admin signed in";
        tracing::subscriber::with_default(sub, || tracing::warn!(url = %url, "plugin registration refused"));
        let out = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
        assert_eq!(out.trim_end().lines().count(), 1, "{out}");
        assert!(out.contains(r"http://x\n2026"), "{out}");
    }

    #[test]
    fn stdout_text_and_json_formatters_never_emit_secret_values() {
        let secret_vals = ["tok-super-secret", "sec-999", "key-abc", "pw-hunter2", "Bearer eyJ...", "gr-xyz", "sess=1"];

        // Text formatter
        let text_buf = BufWriter::default();
        let text_sub = tracing_subscriber::registry().with(
            tracing_subscriber::fmt::layer()
                .with_writer(text_buf.clone())
                .with_ansi(false)
                .fmt_fields(RedactingTextFields),
        );
        tracing::subscriber::with_default(text_sub, || {
            tracing::info!(
                plugin = "demo-books",
                token = secret_vals[0],
                secret = secret_vals[1],
                api_key = secret_vals[2],
                password = secret_vals[3],
                authorization = secret_vals[4],
                grant = secret_vals[5],
                cookie = secret_vals[6],
                "hello text"
            );
        });
        let text_out = String::from_utf8(text_buf.0.lock().unwrap().clone()).unwrap();
        assert!(text_out.contains("demo-books"), "missing safe field: {text_out}");
        assert!(text_out.contains(REDACTED), "missing REDACTED marker: {text_out}");
        for s in secret_vals {
            assert!(!text_out.contains(s), "leaked secret {s:?} in text log: {text_out}");
        }

        // JSON formatter
        let json_buf = BufWriter::default();
        let json_sub = tracing_subscriber::registry().with(
            tracing_subscriber::fmt::layer()
                .with_writer(json_buf.clone())
                .event_format(RedactingJsonEvent)
                .fmt_fields(RedactingTextFields),
        );
        tracing::subscriber::with_default(json_sub, || {
            tracing::info!(
                plugin = "demo-books",
                token = secret_vals[0],
                secret = secret_vals[1],
                key = secret_vals[2],
                password = secret_vals[3],
                authorization = secret_vals[4],
                grant = secret_vals[5],
                cookie = secret_vals[6],
                "hello json"
            );
        });
        let json_out = String::from_utf8(json_buf.0.lock().unwrap().clone()).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(json_out.trim()).expect("valid JSON log line");
        assert_eq!(parsed["fields"]["plugin"], "demo-books");
        assert_eq!(parsed["fields"]["token"], REDACTED);
        assert_eq!(parsed["fields"]["secret"], REDACTED);
        assert_eq!(parsed["fields"]["key"], REDACTED);
        assert_eq!(parsed["fields"]["password"], REDACTED);
        assert_eq!(parsed["fields"]["authorization"], REDACTED);
        assert_eq!(parsed["fields"]["grant"], REDACTED);
        assert_eq!(parsed["fields"]["cookie"], REDACTED);
        for s in secret_vals {
            assert!(!json_out.contains(s), "leaked secret {s:?} in JSON log: {json_out}");
        }
    }

    #[test]
    fn redacting_span_processor_strips_secrets_before_export() {
        let captured = Arc::new(Mutex::new(Vec::new()));
        let provider = SdkTracerProvider::builder()
            .with_span_processor(RedactingSpanProcessor::new(CaptureSpanProcessor { spans: captured.clone() }))
            .build();
        let tracer = provider.tracer("test");
        {
            use opentelemetry::trace::Span as _;
            let mut span = tracer.start("op");
            span.set_attribute(KeyValue::new("plugin", "films"));
            span.set_attribute(KeyValue::new("api_key", "films-secret-123"));
            span.set_attribute(KeyValue::new("authorization", "Bearer top-secret"));
            span.end();
        }
        let spans = captured.lock().unwrap();
        assert_eq!(spans.len(), 1);
        let attrs = &spans[0].attributes;
        assert!(attrs.iter().any(|kv| kv.key.as_str() == "plugin" && kv.value.as_str() == "films"));
        assert!(attrs.iter().any(|kv| kv.key.as_str() == "api_key" && kv.value.as_str() == REDACTED));
        assert!(attrs.iter().any(|kv| kv.key.as_str() == "authorization" && kv.value.as_str() == REDACTED));
        assert!(!attrs.iter().any(|kv| kv.value.as_str().contains("secret")));
    }

    /// What an exported log record said.
    #[derive(Debug, PartialEq)]
    struct Logged {
        scope: String,
        severity: Option<Severity>,
        text: Option<&'static str>,
        body: Option<String>,
        attributes: Vec<(String, String)>,
        traced: bool,
    }

    #[derive(Debug, Default)]
    struct CaptureLogProcessor {
        logs: Arc<Mutex<Vec<Logged>>>,
    }

    impl opentelemetry_sdk::logs::LogProcessor for CaptureLogProcessor {
        fn emit(&self, record: &mut opentelemetry_sdk::logs::SdkLogRecord, scope: &InstrumentationScope) {
            let text = |v: &AnyValue| match v {
                AnyValue::String(s) => s.to_string(),
                other => format!("{other:?}"),
            };
            self.logs.lock().unwrap().push(Logged {
                scope: scope.name().to_owned(),
                severity: record.severity_number(),
                text: record.severity_text(),
                body: record.body().map(text),
                attributes: record.attributes_iter().map(|(k, v)| (k.to_string(), text(v))).collect(),
                traced: record.trace_context().is_some(),
            });
        }
        fn force_flush(&self) -> OTelSdkResult {
            Ok(())
        }
    }

    #[test]
    fn exported_logs_carry_their_level_and_trace_and_never_a_secret() {
        let logs = Arc::new(Mutex::new(Vec::new()));
        let provider =
            SdkLoggerProvider::builder().with_log_processor(CaptureLogProcessor { logs: logs.clone() }).build();
        let tracer = SdkTracerProvider::builder().build().tracer("test");
        let sub = tracing_subscriber::registry()
            .with(tracing_opentelemetry::layer().with_tracer(tracer))
            .with(RedactingOtelLogLayer::new(provider));
        tracing::subscriber::with_default(sub, || {
            tracing::error!(target: "app", "e");
            tracing::warn!(target: "app", "w");
            tracing::info!(target: "app", "i");
            tracing::debug!(target: "app", "d");
            tracing::trace!(target: "app", "t");
            tracing::info!(target: "hyper::proto", "its own exporter's chatter");
            tracing::info!(target: "reqwest::connect", "nor this");
            tracing::info!(target: "opentelemetry_sdk", "nor this");
            let span = tracing::info_span!("request");
            let _in = span.enter();
            tracing::info!(
                target: "app",
                plugin = "films",
                count = 3_i64,
                big = u64::MAX,
                small = 7_u64,
                ok = true,
                ratio = 0.5_f64,
                debugged = ?Some(1),
                api_key = "films-secret-123",
                token_count = 9_i64,
                secret_size = 9_u64,
                password_set = true,
                secret_ratio = 0.5_f64,
                authorization = ?"Bearer top-secret",
                "fields"
            );
        });

        let logs = logs.lock().unwrap();
        let levels: Vec<_> = logs.iter().take(5).map(|l| (l.severity, l.text, l.body.as_deref())).collect();
        assert_eq!(
            levels,
            [
                (Some(Severity::Error), Some("ERROR"), Some("e")),
                (Some(Severity::Warn), Some("WARN"), Some("w")),
                (Some(Severity::Info), Some("INFO"), Some("i")),
                (Some(Severity::Debug), Some("DEBUG"), Some("d")),
                (Some(Severity::Trace), Some("TRACE"), Some("t")),
            ]
        );
        assert_eq!(logs.len(), 6, "the exporters' own targets are never exported: {logs:?}");
        assert!(logs.iter().all(|l| l.scope == "app"));
        assert!(!logs[0].traced, "outside a span: no trace");

        let fields = &logs[5];
        assert!(fields.traced, "inside a span: its trace");
        assert_eq!(fields.body.as_deref(), Some("fields"));
        let attr = |k: &str| fields.attributes.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(attr("plugin"), Some("films"));
        assert_eq!(attr("count"), Some("Int(3)"));
        assert_eq!(attr("big"), Some(u64::MAX.to_string().as_str()), "past i64: as text");
        assert_eq!(attr("small"), Some("Int(7)"));
        assert_eq!(attr("ok"), Some("Boolean(true)"));
        assert_eq!(attr("ratio"), Some("Double(0.5)"));
        assert_eq!(attr("debugged"), Some("Some(1)"));
        for secret in ["api_key", "token_count", "secret_size", "password_set", "secret_ratio", "authorization"] {
            assert_eq!(attr(secret), Some(REDACTED), "{secret}");
        }
    }

    #[test]
    fn w3c_traceparent_propagates_across_extract_and_inject() {
        global::set_text_map_propagator(TraceContextPropagator::new());
        let provider = SdkTracerProvider::builder().build();
        let sub =
            tracing_subscriber::registry().with(tracing_opentelemetry::layer().with_tracer(provider.tracer("test")));

        let mut incoming = HeaderMap::new();
        incoming.insert(
            HeaderName::from_static("traceparent"),
            HeaderValue::from_static("00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01"),
        );

        let mut outbound = HeaderMap::new();
        tracing::subscriber::with_default(sub, || {
            let parent_cx = extract_parent_context(&incoming);
            let span = tracing::info_span!("request");
            let _ = span.set_parent(parent_cx);
            let _enter = span.enter();
            assert_eq!(current_trace_id().as_deref(), Some("4bf92f3577b34da6a3ce929d0e0e4736"));
            inject_into_header_map(&mut outbound);
        });

        let tp = outbound.get("traceparent").and_then(|v| v.to_str().ok()).expect("traceparent injected");
        assert!(tp.starts_with("00-4bf92f3577b34da6a3ce929d0e0e4736-"), "unexpected traceparent: {tp}");
        assert!(!tp.contains("00f067aa0ba902b7"), "child span should have its own span id: {tp}");
    }
}
