// Every route the SDK serves a plugin on, and every service it names, is in
// the plugin guides.
import { test } from "node:test";
import assert from "node:assert/strict";
import { codeSpans, routes, services, undocumented } from "../check-contract-docs.mjs";

test("routes are read from the router's .route calls, on one line or two", () => {
  const rust = `Router::new()
        .route("/v1/manifest", get(manifest::<P>))
        .route(
            "/v1/events",
            post(accept),
        )
        .layer(x)`;
  assert.deepEqual(routes(rust), ["/v1/manifest", "/v1/events"]);
});

test("services are the module's string consts, not its lists", () => {
  const rust = `/// One.
pub const CALENDAR: &str = "calendar";
pub const TITLES: [&str; 1] = [CALENDAR];
pub const PROGRESS_WRITE: &str = "progress.write";`;
  assert.deepEqual(services(rust), [
    { name: "CALENDAR", value: "calendar" },
    { name: "PROGRESS_WRITE", value: "progress.write" },
  ]);
});

test("code spans are inline ones, fenced blocks aside", () => {
  const md = "Uses `a` and `GET /v1/b`.\n```json\n{ \"c\": 1 }\n```\nthen `d`";
  assert.deepEqual([...codeSpans(md)], ["a", "GET /v1/b", "d"]);
});

const sdk = {
  routes: ["/v1/open/{viewer}", "/v1/asset/{*asset_id}"],
  services: [{ name: "SIDECAR_WRITE", value: "sidecar.write" }],
};

test("a route matches a span naming it, its parameters by any name, with a method or query", () => {
  const md = "`GET /v1/open/{viewer}?item=…` and `GET /v1/asset/{id}`, `sidecar.write`";
  assert.deepEqual(undocumented(sdk, [md]), []);
});

test("what no guide names is reported, a mention outside backticks not counting", () => {
  const md = "GET /v1/open/{viewer} writes with sidecar.write; `/v1/asset/{id}/more`";
  assert.deepEqual(undocumented(sdk, [md]), [
    "route /v1/open/{viewer}",
    "route /v1/asset/{*asset_id}",
    "service sidecar.write (service::SIDECAR_WRITE)",
  ]);
});

test("a service is named by a span of its name alone", () => {
  const one = { routes: [], services: [{ name: "PROGRESS", value: "progress" }] };
  assert.deepEqual(undocumented(one, ["`progress.write`"]), ["service progress (service::PROGRESS)"]);
  assert.deepEqual(undocumented(one, ["`progress`"]), []);
});
