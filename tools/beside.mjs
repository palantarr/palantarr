#!/usr/bin/env node
// This checkout with the plugins of repositories lifted out of it put back,
// from the folders they're worked on in, so one workspace builds them all:
//
//   PALANTARR_HOME="$(node tools/beside.mjs ../palantarr-integrations [folder...])" ./palantarr.sh up
//
// Writes target/beside/ and prints where it is. Nothing committed changes:
// each folder's plugins and crates go where they were lifted from, over any
// here, and the workspace has what their manifests take from their own.
// Run again, only what changed is copied, so a rebuild stays incremental.
import { execFileSync } from "node:child_process";
import { existsSync, linkSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { pathToFileURL } from "node:url";

import { repo } from "./lift/groups.mjs";

const OUT = join(repo, "target", "beside");
/** What a lifted repository has of its own; the rest was made from this one. */
const THEIRS = /^(plugins|crates|tests|registry\/(icons|screenshots))\//;

const git = (at, ...args) => execFileSync("git", ["-C", at, ...args], { encoding: "utf8", maxBuffer: 1 << 26 }).split("\0").filter(Boolean);
const working = (at) => {
  const gone = new Set(git(at, "ls-files", "-z", "--deleted"));
  return [...new Set(git(at, "ls-files", "-z", "--cached", "--others", "--exclude-standard"))].filter((f) => !gone.has(f) && !f.endsWith("/"));
};

/** `root` (this Cargo.toml) with each dependency of `theirs` it lacks:
 *  palantarr's own by the path it has once put back. */
export function withDependencies(root, theirs) {
  const heading = "\n[workspace.dependencies]\n";
  const names = (toml) => {
    const start = toml.indexOf(heading) + heading.length;
    const end = toml.indexOf("\n[", start);
    return new Map(toml.slice(start, end === -1 ? undefined : end).split("\n").flatMap((l) => (/^[A-Za-z0-9_-]+ *=/.test(l) ? [[l.split(/ *=/)[0], l]] : [])));
  };
  const have = names(root);
  const missing = theirs.flatMap((t) => [...names(t)]).filter(([name], i, all) => !have.has(name) && all.findIndex(([n]) => n === name) === i);
  return root.replace(heading, () => heading + missing.map(([, line]) => `${line}\n`).join(""));
}

/** The registry index `own` with the entries of `theirs` it lacks. */
export function withEntries(own, theirs) {
  const entries = (text) => text.split(/^(?= {2}- id: )/m).slice(1).map((e) => [/id: (\S+)/.exec(e)[1], `${e.trimEnd()}\n`]);
  const have = new Set(entries(own).map(([id]) => id));
  return [own.trimEnd(), ...theirs.flatMap(entries).filter(([id]) => !have.has(id)).map(([, e]) => `\n${e.trimEnd()}`)].join("\n") + "\n";
}

/** docker-bake.hcl's PLUGINS and DEVICE_PLUGINS with those of `theirs`. */
export function withImages(own, theirs) {
  const listed = (hcl, name) => [...(new RegExp(`^variable "${name}" \\{[^]*?^\\}`, "m").exec(hcl)?.[0] ?? "").matchAll(/"([a-z0-9-]+)"/g)].map((m) => m[1]);
  return ["PLUGINS", "DEVICE_PLUGINS"].reduce((hcl, name) => {
    const all = [...new Set([hcl, ...theirs].flatMap((h) => listed(h, name)))];
    return hcl.replace(new RegExp(`(^variable "${name}" \\{\\n {2}default = )\\[[^]*?\\]`, "m"), (_, head) => `${head}[${all.map((p) => `"${p}"`).join(", ")}]`);
  }, own);
}

/** Puts `bytes` at `to` when it isn't that already. */
function put(to, bytes) {
  if (existsSync(to) && statSync(to).isFile() && readFileSync(to).equals(bytes)) return;
  mkdirSync(dirname(to), { recursive: true });
  writeFileSync(to, bytes);
}

function beside(folders) {
  const from = new Map(working(repo).map((f) => [f, join(repo, f)]));
  for (const folder of folders) for (const f of working(folder).filter((f) => THEIRS.test(f))) from.set(f, join(folder, f));
  const read = (at, file) => (existsSync(join(at, file)) ? readFileSync(join(at, file), "utf8").replace(/\r\n/g, "\n") : "");
  const merge = (file, how) => how(read(repo, file), folders.map((f) => read(f, file)));
  const made = {
    "Cargo.toml": merge("Cargo.toml", withDependencies),
    "docker-bake.hcl": merge("docker-bake.hcl", withImages),
    "registry/index.yaml": merge("registry/index.yaml", withEntries),
  };
  for (const [file, at] of from) if (!(file in made) && file !== "Cargo.lock") put(join(OUT, file), readFileSync(at));
  for (const [file, text] of Object.entries(made)) put(join(OUT, file), Buffer.from(text));
  for (const old of readdirSync(OUT, { recursive: true, withFileTypes: true })) {
    const file = relative(OUT, join(old.parentPath, old.name)).replaceAll("\\", "/");
    if (old.isFile() && !from.has(file) && !/^(target\/|\.env$)/.test(file)) rmSync(join(OUT, file));
  }
  // The settings `up` reads, the same file rather than a second copy of them.
  if (existsSync(join(repo, ".env")) && !existsSync(join(OUT, ".env"))) linkSync(join(repo, ".env"), join(OUT, ".env"));
  put(join(OUT, "Cargo.lock"), readFileSync(join(repo, "Cargo.lock")));
  execFileSync("cargo", ["metadata", "--format-version", "1"], { cwd: OUT, stdio: ["ignore", "ignore", "inherit"], maxBuffer: 1 << 28 });
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const folders = process.argv.slice(2).map((f) => resolve(f));
  const wrong = folders.find((f) => !existsSync(join(f, "plugins")));
  if (!folders.length || wrong) {
    console.error(wrong ? `${wrong} has no plugins/` : "usage: node tools/beside.mjs <lifted repository's folder>...");
    process.exit(2);
  }
  beside(folders);
  console.log(OUT.replaceAll("\\", "/"));
}
