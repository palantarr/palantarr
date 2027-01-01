// Only an integration plugin names an outside tool (CLAUDE.md, principle 1):
// the core (every crate, the web shell, the desktop app, the deployment
// files, the tools, the dev CLI, CI and the docs) and the generic
// plugins don't, code or docs. The tools are the integration
// plugins' own names (`plugins/<tool>-integration`), less the words every
// deployment says anyway and, in the plugins and the crates they share
// (principle 11), the catalogues `crates/titles` names as shared
// `external_ids` schemes. The core proper, the contract included, names
// none: it holds schemes opaque.
//
//   node .github/scripts/outside-names.mjs
import { execFileSync } from "node:child_process";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

/** Integrations named for what palantarr itself runs on or is kept at, not
 *  for a tool: words the core uses itself. */
const COMMON = ["docker", "kubernetes", "github"];

/** An outside tool's own words for its things: the core names the thing
 *  for what it is (a file hash by how it's computed). */
export const TERMS = ["moviehash"];

/** Where a name is allowed outside an integration, and why. */
export const ALLOWED = [
  { path: "plugins/demo-books/", name: "gutenberg", why: "its books' source, credited" },
  { path: "plugins/demo-books/", name: "librivox", why: "its readings' source, credited" },
  { path: "crates/probe/", name: "opensubtitles", why: "the hash's name" },
  { path: ".github/scripts/tests/lift-plugin.test.mjs", name: "radarr", why: "a plugin lifted with a shared crate besides the SDK" },
  ...["yt-dlp", "emulatorjs", "vlc", "dolphin"].map((name) => ({ path: "tools/lift-groups.json", name, why: "an integration that isn't in the integrations' group" })),
  { path: ".github/scripts/tests/dockerfiles.test.mjs", name: "yt-dlp", why: "that integration's image" },
  { path: ".github/workflows/e2e-integration.yml", name: "qbittorrent", why: "the integrations' tests, one by name" },
  ...["tmdb", "igdb"].flatMap((name) => [
    { path: ".github/workflows/e2e-integration.yml", name, why: "the catalogue tests' keys" },
    { path: "docs/developing/plugins/rust.md", name, why: "the catalogue tests' keys" },
    { path: "deploy/dev/media.json", name, why: "the dev stack's media, identified by the catalogue" },
  ]),
  { path: ".github/demo-media.json", name: "librivox", why: "a reading's source, credited" },
  { path: ".github/demo-media.json", name: "emulatorjs", why: "the files its screen in the demo needs, credited" },
  { path: ".github/demo-media.json", name: "vlc", why: "what a disc recorded for the demo needs to play for real" },
  { path: "web/tests/demo.test.mjs", name: "emulatorjs", why: "its stand-in in the demo" },
  { path: "docs/developing/palantarr/dev-loop.md", name: "igdb", why: "the dev stack's media, identified by the catalogue" },
  ...["docs/developing/palantarr/architecture.md", "tools/lift-groups.json"].map((path) => ({
    path,
    name: "emby",
    why: "crates/emby-client, by its name, as its integrations share it",
  })),
  ...["archive-org", "librivox", "gutenberg", "youtube"].map((name) => ({
    path: "deploy/dev/media.json",
    name,
    why: "the dev stack's public-domain media, asked of the integration holding it",
  })),
];

const CORE = ["crates/", "web/", "desktop/", "deploy/", "tools/", ".github/", "palantarr.sh", "docs/developing/", "docs/administering/", "docs/operating/", "docs/README.md", "README.md"];
/** Where even the shared catalogues aren't named: the core less the
 *  crates the plugins share, and the contract. */
const STRICT = ["crates/sdk/", "crates/server/", "crates/store/", ...CORE.filter((c) => c !== "crates/")];
/** The shared schemes' constants. */
const SCHEMES = "crates/titles/src/scheme.rs";
// Copies of plugins' files, recorded answers, and what exists to serve the
// integrations: the *arr and Emby clients (principle 11) and the contract's checks of
// each; the copy-paste and CRAP baselines (paths), and this check's own lists.
const SKIPPED = [
  "web/assets/demo/",
  "web/landing",
  "/tests/upstream/",
  "crates/arr-client/",
  "crates/emby-client/",
  "deploy/helm/palantarr/files/plugin-pods.yaml",
  "crates/conformance/",
  ".github/clones.json",
  ".github/crap.json",
  ".github/listing-pictures.json",
  ".github/silent-failures.json",
  ".github/scripts/outside-names.mjs",
  ".github/scripts/tests/outside-names.test.mjs",
];
const TEXT = /(\.(rs|mjs|js|html|css|json|ya?ml|toml|sh|ps1|py|md|tpl|hcl|template|txt)|(^|\/|\.)Dockerfile)$/;

/** The tools, from the integration folders, less schemes and common words;
 *  and their own [`TERMS`]. */
export function tools(integrations, schemes) {
  const named = integrations.map((d) => d.replace(/-integration$/, "")).filter((t) => !schemes.includes(t) && !COMMON.includes(t));
  return [...named, ...TERMS];
}

/** Whether `path` is the core's or a generic plugin's. */
export function covered(path) {
  if (SKIPPED.some((s) => path.includes(s)) || !TEXT.test(path)) return false;
  if (CORE.some((c) => path.startsWith(c))) return true;
  const plugin = path.match(/^plugins\/([^/]+)\//);
  return Boolean(plugin) && !plugin[1].endsWith("-integration");
}

/** The schemes in `source`, a file of `pub const`s. */
export function schemes(source) {
  return [...source.matchAll(/pub const [A-Z_]+: &str = "([^"]+)";/g)].map((m) => m[1]);
}

/** Each line of `files` (`{path, text}`) naming one of `names`, or in the
 *  core proper one of `strict`, but where `allowed` lets it. */
export function problems(files, names, strict = names, allowed = ALLOWED) {
  return scan(files, names, strict, allowed).found;
}

/** The allowances in `allowed` no line of `files` needs. */
export function unused(files, names, strict = names, allowed = ALLOWED) {
  const { used } = scan(files, names, strict, allowed);
  return allowed.filter((a) => !used.has(a));
}

function scan(files, names, strict, allowed) {
  const pattern = (list) =>
    new RegExp(`(?<![a-z0-9])(${list.map((n) => n.replace(/[.-]/g, "\\$&")).join("|")})(?![a-z0-9])`, "i");
  const [word, contract] = [pattern(names), pattern(strict)];
  const found = [];
  const used = new Set();
  for (const { path, text } of files) {
    const re = STRICT.some((c) => path.startsWith(c)) ? contract : word;
    text.split("\n").forEach((line, i) => {
      const m = line.match(re);
      if (!m) return;
      const name = m[1].toLowerCase();
      const allowance = allowed.find((a) => path.startsWith(a.path) && a.name === name);
      if (allowance) used.add(allowance);
      else found.push(`${path}:${i + 1}: ${name}`);
    });
  }
  return { found, used };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const repo = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
  const integrations = readdirSync(join(repo, "plugins")).filter((d) => d.endsWith("-integration"));
  const shared = schemes(readFileSync(join(repo, SCHEMES), "utf8"));
  if (!shared.length) throw new Error(`no schemes in ${SCHEMES}: the shared catalogues can't be read`);
  const files = execFileSync("git", ["ls-files"], { cwd: repo, encoding: "utf8" })
    .split("\n")
    .filter(covered)
    .map((path) => ({ path, text: readFileSync(join(repo, path), "utf8") }));
  const [names, strict] = [tools(integrations, shared), tools(integrations, [])];
  const found = problems(files, names, strict);
  if (found.length) {
    console.error(`FAIL only an integration names an outside tool:\n  ${found.join("\n  ")}`);
    process.exit(1);
  }
  const idle = unused(files, names, strict);
  if (idle.length) {
    console.error(`FAIL an allowance matches nothing:\n  ${idle.map((a) => `${a.path} ${a.name} (${a.why})`).join("\n  ")}`);
    process.exit(1);
  }
  console.log("ok   only an integration names an outside tool");
}
