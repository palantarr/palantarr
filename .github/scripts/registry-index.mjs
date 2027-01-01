// The registry index's uses, offers, upstream and requires, from each
// plugin's manifest (its binary's `--manifest`), so the store says what a
// plugin is for, where its upstream usually runs, and whether this server
// can run it, before it's installed; and docs/PROJECT_STATUS.md's maturity
// table, from its statuses.
//
//   node .github/scripts/registry-index.mjs           rewrite registry/index.yaml
//   node .github/scripts/registry-index.mjs --check   fail if it's out of date
//
// And that every image and Wasm reference names what CI publishes: a plugin's
// folder as `palantarr-plugin-<folder>` (and `-wasm`), built as
// .github/scripts/plugins.sh lists. A plugin that runs a process can't run
// hosted: its crate is no cdylib, and its entry lists no Wasm component.
//
// Needs `cargo build --bins` first.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { plugins, root } from "./lib/manifests.mjs";

// Media types stay as written: some depend on a setting.
const GENERATED = ["uses", "offers", "upstream", "requires"];

/** `index` (the YAML text) with each plugin's generated fields from its
 *  manifest in `manifests` (by id), after its icon. */
export function fill(index, manifests) {
  const lines = index.split("\n");
  const out = [];
  let id = null;
  for (const line of lines) {
    const entry = /^ {2}- id: (\S+)$/.exec(line);
    if (entry) {
      id = entry[1];
      if (!manifests[id]) throw new Error(`no manifest for ${id}`);
    }
    if (id && GENERATED.some((f) => line.startsWith(`    ${f}:`))) continue;
    out.push(line);
    if (id && line.startsWith("    icon:")) out.push(...generated(manifests[id]));
  }
  return out.join("\n");
}

// docs/PROJECT_STATUS.md's maturity table, by registry status.
const MATURITY = [
  ["in-use", "In use"],
  ["tested-upstream", "Tested against its upstream"],
  ["tested-deployed", "Tested in the deployed stack"],
  ["prototype", "Prototype"],
];

/** `status` (PROJECT_STATUS.md's text) with its maturity table written from
 *  `index`'s statuses. */
export function maturity(status, index) {
  const by = Object.fromEntries(MATURITY.map(([s]) => [s, []]));
  for (const [id, s] of statuses(index)) if (by[s]) by[s].push(id);
  const rows = MATURITY.map(([s, label]) => {
    const ids = by[s].sort().map((i) => "`" + i + "`");
    return `| ${label} | ${ids.length ? ids.join(", ") : "none"} |`;
  });
  const lines = status.split("\n");
  const start = lines.indexOf("| Maturity | Plugins |");
  if (start === -1) throw new Error("no maturity table");
  let end = start + 2;
  while (end < lines.length && lines[end].startsWith("|")) end++;
  return [...lines.slice(0, start + 2), ...rows, ...lines.slice(end)].join("\n");
}

/** Each plugin's `status` in `index` (the YAML text), by id. */
export function statuses(index) {
  const out = new Map();
  let id = null;
  for (const line of index.split("\n")) {
    const entry = /^ {2}- id: (\S+)$/.exec(line);
    if (entry) id = entry[1];
    const s = /^ {4}status: (\S+)$/.exec(line);
    if (id && s) out.set(id, s[1]);
  }
  return out;
}

/** Problems with `index`'s image and Wasm references: each must be
 *  `palantarr-plugin-<folder>` (`-wasm`), its folder from `dirs` (by id), and
 *  that folder in `built.images` or `built.wasm` (plugins.sh's lists), a
 *  Wasm one's not in `built.processes`. */
export function artifacts(index, dirs, built) {
  const problems = [];
  let id = null;
  for (const line of index.split("\n")) {
    const entry = /^ {2}- id: (\S+)$/.exec(line);
    if (entry) id = entry[1];
    const ref = /^ {8}(image|wasm): (\S+)$/.exec(line);
    if (!id || !ref) continue;
    const [, kind, value] = ref;
    const dir = dirs[id];
    if (!dir) {
      if (problems.at(-1) !== `${id}: no plugin folder`) problems.push(`${id}: no plugin folder`);
      continue;
    }
    const want = `palantarr-plugin-${dir}${kind === "wasm" ? "-wasm" : ""}`;
    const name = value.replace(/[:@].*$/, "").split("/").at(-1);
    if (name !== want) problems.push(`${id}: ${kind} ${value} isn't ${want}`);
    else if (kind === "wasm" && built.processes.includes(dir)) problems.push(`${id}: wasm ${value}: ${dir} runs a process, so it can't run hosted`);
    else if (kind === "image" && !built.images.includes(dir)) problems.push(`${id}: image ${value}: ${dir} has no Dockerfile`);
    else if (kind === "wasm" && !built.wasm.includes(dir)) problems.push(`${id}: wasm ${value}: ${dir} isn't a cdylib`);
  }
  return problems;
}

/** The plugin folders built as a Wasm component (`built.wasm`) that run a
 *  process (`built.processes`), which a component can't. */
export function hostable(built) {
  return built.wasm
    .filter((dir) => built.processes.includes(dir))
    .map((dir) => `${dir} runs a process, so it can't run hosted: drop \`cdylib\` from its Cargo.toml`);
}

/** Which of `ids` (every plugin's) `index` has no entry for: a plugin
 *  the store would never offer. */
export function unlisted(index, ids) {
  const listed = new Set();
  for (const line of index.split("\n")) {
    const entry = /^ {2}- id: (\S+)$/.exec(line);
    if (entry) listed.add(entry[1]);
  }
  return ids.filter((id) => !listed.has(id));
}

function generated(m) {
  const lists = {
    uses: m.uses || [],
    offers: [...new Set((m.offers || []).map((o) => o.capability))],
  };
  return [
    ...Object.entries(lists)
      .filter(([, v]) => v.length)
      .map(([k, v]) => `    ${k}: [${v.join(", ")}]`),
    ...(m.upstream ? [`    upstream: ${m.upstream}`] : []),
    ...(m.requires?.length ? [`    requires: [${m.requires.join(", ")}]`] : []),
  ];
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const file = join(root, "registry", "index.yaml");
  const before = readFileSync(file, "utf8");
  const found = plugins(root);
  const after = fill(before, Object.fromEntries(Object.entries(found).map(([id, p]) => [id, p.manifest])));
  const list = (what) =>
    execFileSync("bash", [join(dirname(fileURLToPath(import.meta.url)), "plugins.sh"), what], { encoding: "utf8" })
      .split(/\r?\n/)
      .filter(Boolean);
  const built = { images: list("images"), wasm: list("wasm"), processes: list("processes") };
  const unhostable = hostable(built);
  if (unhostable.length) {
    console.error(`FAIL plugins built as Wasm components run a process:\n  ${unhostable.join("\n  ")}`);
    process.exit(1);
  }
  const wrong = artifacts(
    after,
    Object.fromEntries(Object.entries(found).map(([id, p]) => [id, p.dir])),
    built,
  );
  if (wrong.length) {
    console.error(`FAIL registry/index.yaml names artifacts CI doesn't publish:\n  ${wrong.join("\n  ")}`);
    process.exit(1);
  }
  const missing = unlisted(after, Object.keys(found));
  if (missing.length) {
    console.error(`FAIL registry/index.yaml has no entry for: ${missing.join(", ")}`);
    process.exit(1);
  }
  // This repository's alone: a lifted one has its index only.
  const statusFile = join(root, "docs", "PROJECT_STATUS.md");
  const statusBefore = existsSync(statusFile) ? readFileSync(statusFile, "utf8") : null;
  const statusAfter = statusBefore === null ? null : maturity(statusBefore, after);
  if (process.argv.includes("--check")) {
    if (after !== before || statusAfter !== statusBefore) {
      console.error(
        "FAIL registry/index.yaml's uses, offers, upstream or requires differ from the manifests, or PROJECT_STATUS.md's maturity from its statuses: node .github/scripts/registry-index.mjs",
      );
      process.exit(1);
    }
    console.log("ok   registry/index.yaml matches every plugin's manifest; PROJECT_STATUS.md, its statuses");
  } else {
    writeFileSync(file, after);
    if (statusAfter !== null) writeFileSync(statusFile, statusAfter);
  }
}
