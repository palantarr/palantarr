# Monitoring & observability

Part of [Administering](../README.md#administering).

`palantarr-server` and every Rust plugin built on `palantarr-sdk` emit
**OpenTelemetry traces, metrics, and logs** over OTLP/HTTP, with W3C
`traceparent` propagation from the browser through nginx, the server, and every
plugin call.

When `OTEL_EXPORTER_OTLP_ENDPOINT` is unset, nothing is exported and logs go to
stdout as usual.

## The Log page

**Log**, in the sidebar for administrators (and any group that may run the
Doctor's fixes), shows what the server did and what went wrong, newest first
and as it happens. It opens on what matters: warnings and errors,
administrative actions, plugins registering, going quiet and coming back,
jobs starting and ending, and installs. Choose **Everything** for the rest,
one plugin, or words to find; **Pause** holds it still, **Copy** takes what's
shown.

- It's the last of the server's log, in its memory: a restart begins it
  again, and the oldest lines make room for the new. For a log that's kept,
  use the container's own, or export it (below).
- It holds what `RUST_LOG` lets through: at `warn`, only warnings, errors and
  administrative actions.
- A plugin's own warnings and errors come with its next registration, under
  its name, if it's built on `palantarr-sdk` or sends them
  ([Registering](../developing/plugins/overview.md#registering)). The rest of
  what it logs is in its container's log. A plugin that can't reach the
  server can't send any: look in its container.

## Configuration

The variables are in [Configuration](configuration.md#logs-and-telemetry-server-and-plugins).

### Helm

Point `observability.otlpEndpoint` at your cluster's OpenTelemetry Collector in
both the core chart and each plugin release (the Helm charts ship no LGTM stack
of their own):

```yaml
# palantarr values.yaml
observability:
  otlpEndpoint: http://otel-collector.monitoring.svc:4318
  logFormat: json
```

### Docker Compose (local LGTM)

From a checkout [set up for Compose](docker.md), `compose.dev.yaml` adds `grafana/otel-lgtm` to inspect
traces (Tempo), metrics (Prometheus/Mimir), and logs (Loki) locally in Grafana:

```bash
OTEL_EXPORTER_OTLP_ENDPOINT=http://otel-lgtm:4318 \
docker compose -f compose.yaml -f compose.dev.yaml up -d
```

Open Grafana at `http://localhost:3000` (default `admin` / `admin`) and open the
provisioned **palantarr — Overview** dashboard.

### Minikube (`./palantarr.sh up`)

`./palantarr.sh up` deploys `deploy/observability/lgtm.yaml` alongside the
local stack (set `PALANTARR_OBSERVABILITY=false` to skip it) and exposes Grafana
at `http://grafana.palantarr.localhost`.

## What is exported

### Traces

- **Browser → web → server → plugins:** `web/lib/api.js` sends a W3C
  `traceparent` header on every API call and forwards `trace_id` on uncaught
  browser errors (`POST /api/v1/client-error`). The web pod's nginx access log
  outputs JSON containing both `traceparent` and the server's `x-trace-id`.
- **Server spans:** `http.request` (named by route template, never raw path),
  `plugin.call` per plugin in a fan-out (`plugin`, `capability`, `outcome`,
  `timed_out`), `policy.evaluate`, `doctor.report` / `doctor.check`,
  `registry.register`, and SQLite `store` operations.

### Metrics

All metric labels are strictly low-cardinality (never user IDs, emails, or raw
URL paths):

| Metric | Labels | Description |
|---|---|---|
| `palantarr_http_requests_total` | `side`, `method`, `route`, `status_class` | HTTP request count |
| `palantarr_http_request_duration_seconds` | `side`, `method`, `route`, `status_class` | HTTP latency histogram |
| `palantarr_plugin_calls_total` | `plugin`, `capability`, `outcome` | Outbound server → plugin calls (`ok`, `error`, `timeout`) |
| `palantarr_plugin_call_duration_seconds` | `plugin`, `capability`, `outcome` | Outbound plugin call latency |
| `palantarr_plugins_live` | — | Currently live registered plugins |
| `palantarr_plugin_heartbeat_age_seconds` | `plugin` | Seconds since last plugin registration |
| `palantarr_store_db_bytes` | — | SQLite database file size on disk |
| `palantarr_doctor_check_ok` | `check`, `severity` | Doctor check status (`1` ok, `0` failed) |
| `palantarr_policy_denials_total` | `reason` (`denied` / `error`) | Items filtered out by policies |

### Audit trail

Administrative actions are emitted on the `audit` target at `info` (always on,
even when `RUST_LOG=warn`): user group changes, plugin
install/uninstall/forget (default plugins' installs as `deployment`), plugin
permission approvals, plugin UI trust changes, plugin settings updates
(setting names only), provider order updates, default Home layout updates,
Doctor fixes, request approvals/declines, and policy limit changes.

### Privacy & secret redaction

A redaction layer wraps stdout (text and JSON), OTLP trace spans, and OTLP logs
and the Log page, so sensitive field names (`token`, `secret`, `key`, `password`, `authorization`,
`cookie`, `grant`, `x-auth-request-*`) are always replaced with `[REDACTED]`
before leaving the process. On the Log page, and in what a plugin sends for
it, secrets in an address (`?api_key=…`, `name:password@`) are too.

## Doctor check

When `OTEL_EXPORTER_OTLP_ENDPOINT` is configured, the Doctor registers an
**Observability exporter** (`observability`, warning severity) check verifying
that the collector endpoint is reachable.
