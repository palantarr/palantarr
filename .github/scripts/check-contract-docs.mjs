// Every route the SDK serves a plugin on (crates/sdk/src/runtime/routes.rs)
// and every service it names (crates/sdk/src/service.rs) is in a plugin
// guide (docs/developing/plugins/*.md, the generated reference aside),
// backticked: a route by its path, its parameters by any name; a service by
// its name alone.
//
//   node .github/scripts/check-contract-docs.mjs
//
// Run from the repository root (CI does).
import { readdirSync, readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

const GUIDES = "docs/developing/plugins";

/** The paths of a router's `.route("...")` calls. */
export function routes(rust) {
  return [...rust.matchAll(/\.route\(\s*"([^"]+)"/g)].map(([, path]) => path);
}

/** A module's string consts, `{ name, value }`. */
export function services(rust) {
  return [...rust.matchAll(/pub const (\w+): &str = "([^"]+)";/g)].map(([, name, value]) => ({ name, value }));
}

/** The text of a markdown document's inline code spans, fenced blocks left out. */
export function codeSpans(md) {
  const text = md.replace(/\r/g, "").replace(/^```[^\n]*\n[\s\S]*?^```$/gm, "");
  return new Set([...text.matchAll(/`([^`\n]+)`/g)].map(([, span]) => span));
}

/** A path with its parameters' names left out: `/v1/a/{*x}` is `/v1/a/{}`. */
const shape = (path) => path.replace(/\{[^}]*\}/g, "{}");

/** The paths a span names, by their shapes. */
const pathsIn = (span) => [...span.matchAll(/\/[\w./{}*-]*/g)].map(([p]) => shape(p));

/** What of `sdk` (`{ routes, services }`) no document in `docs` names. */
export function undocumented(sdk, docs) {
  const spans = docs.flatMap((md) => [...codeSpans(md)]);
  const named = new Set(spans);
  const paths = new Set(spans.flatMap(pathsIn));
  return [
    ...sdk.routes.filter((r) => !paths.has(shape(r))).map((r) => `route ${r}`),
    ...sdk.services.filter((s) => !named.has(s.value)).map((s) => `service ${s.value} (service::${s.name})`),
  ];
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const sdk = {
    routes: routes(readFileSync("crates/sdk/src/runtime/routes.rs", "utf8")),
    services: services(readFileSync("crates/sdk/src/service.rs", "utf8")),
  };
  const docs = readdirSync(GUIDES)
    .filter((f) => f.endsWith(".md") && f !== "reference.md")
    .map((f) => readFileSync(`${GUIDES}/${f}`, "utf8"));
  const missing = undocumented(sdk, docs);
  if (missing.length) {
    console.error(`FAIL every SDK route and service is in the plugin guides (${GUIDES}):\n  ${missing.join("\n  ")}`);
    process.exit(1);
  }
  console.log(`ok   ${sdk.routes.length} routes and ${sdk.services.length} services, each in the plugin guides`);
}
