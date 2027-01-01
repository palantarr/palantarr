// Which plugins move out of this repository together (tools/lift-groups.json),
// which of the crates go with them, and what would stop them.
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { dirname, join, posix } from "node:path";
import { fileURLToPath } from "node:url";

export const repo = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
export const read = (path) => readFileSync(join(repo, path), "utf8").replace(/\r\n/g, "\n");

/** What `git ls-files` says of the repository `at`. Windows' limit on a
 *  path's length lifted: git calls a file past it deleted. */
export const lsFiles = (at, ...args) =>
  execFileSync("git", ["-C", at, "-c", "core.longpaths=true", "ls-files", "-z", ...args], { encoding: "utf8", maxBuffer: 1 << 26 }).split("\0").filter(Boolean);

/** The files of the repository `at`, those not committed yet included. */
export function files(at = repo) {
  const gone = new Set(lsFiles(at, "--deleted"));
  return [...new Set(lsFiles(at, "--cached", "--others", "--exclude-standard"))].filter((f) => !gone.has(f));
}

/** The palantarr packages a Cargo.toml depends on, each once: `test` when
 *  only its tests do. */
export function dependencies(manifest) {
  const found = new Map();
  let section = "";
  for (const line of manifest.split("\n")) {
    section = /^\[(.+)\]$/.exec(line)?.[1] ?? section;
    const name = /^(palantarr-[a-z0-9-]+)(?:\.workspace)? *=/.exec(line)?.[1];
    if (!name || !section.endsWith("dependencies")) continue;
    const test = section.endsWith("dev-dependencies");
    found.set(name, { name, test: test && (found.get(name)?.test ?? true) });
  }
  return [...found.values()];
}

/** Every package here, by name: its folder, what it depends on, and whether
 *  it can be published. */
export function packages(paths = files(), text = read) {
  const out = {};
  for (const path of paths.filter((p) => /^([^/]+\/){1,2}Cargo\.toml$/.test(p))) {
    const manifest = text(path);
    const name = /^name = "([^"]+)"/m.exec(manifest)?.[1];
    if (!name) continue;
    const needs = dependencies(manifest).filter((d) => d.name !== name);
    out[name] = { name, folder: posix.dirname(path), needs, published: !/^publish = false$/m.test(manifest) };
  }
  return out;
}

const isPlugin = (p) => p.folder.startsWith("plugins/");
const isCrate = (p) => p.folder.startsWith("crates/");

/** The group each plugin folder is in: the one naming it, else the one whose
 *  pattern (`*-suffix`) it fits, else none (it stays here). */
export function groupOf(groups, plugin) {
  const named = Object.keys(groups).find((g) => groups[g].plugins.includes(plugin));
  const fits = (pattern) => pattern.startsWith("*") && plugin.endsWith(pattern.slice(1));
  return named ?? Object.keys(groups).find((g) => groups[g].plugins.some(fits));
}

/** The plugin folders `name` lifts: a group's, or the one plugin's. */
export function members(groups, name, all) {
  const plugins = Object.values(all).filter(isPlugin).map((p) => posix.basename(p.folder)).sort();
  if (groups[name]) return plugins.filter((p) => groupOf(groups, p) === name);
  return plugins.filter((p) => p === name);
}

/** The test packages (`tests/<folder>`) that go with `name`: a group's own,
 *  none with one plugin of it. */
export const testsOf = (groups, name) => groups[name]?.tests ?? [];

/** Why crate `name` can't go with the plugins in `going`: who else ships
 *  with it. A test package, or another's tests, don't hold it. */
function holders(all, name, going) {
  return Object.values(all).filter(
    (p) => !going.has(p.name) && !p.folder.startsWith("tests/") && p.needs.some((d) => d.name === name && (!d.test || isPlugin(p))),
  );
}

/** What lifting the plugin folders `plugins` takes: the crates only they use
 *  (`moves`), those others use too (`shared`), each with who (`by`), its test
 *  packages `tests`, and the packages staying here that name what goes
 *  (`behind`). */
export function plan(all, plugins, tests = []) {
  const suites = Object.values(all).filter((p) => tests.some((t) => p.folder === `tests/${t}`));
  const lifted = Object.values(all).filter((p) => isPlugin(p) && plugins.includes(posix.basename(p.folder)));
  const going = new Set(lifted.map((p) => p.name));
  for (const name of going) {
    for (const d of all[name]?.needs ?? []) if (all[d.name] && isCrate(all[d.name])) going.add(d.name);
  }
  const reached = [...going].filter((n) => isCrate(all[n]));
  for (let held = true; held; ) {
    held = reached.filter((n) => going.has(n) && holders(all, n, going).length);
    held.forEach((n) => going.delete(n));
    held = held.length > 0;
  }
  const who = (list) => list.map((p) => posix.basename(p.folder)).sort();
  const users = (n) => who([...going].map((g) => all[g]).filter((p) => p.needs.some((d) => d.name === n)));
  const moves = reached.filter((n) => going.has(n)).sort().map((n) => ({ ...all[n], by: users(n) }));
  const shared = reached.filter((n) => !going.has(n) && users(n).length).sort().map((n) => ({ ...all[n], by: who(holders(all, n, going)) }));
  const behind = Object.values(all)
    .filter((p) => !going.has(p.name) && !suites.includes(p))
    .map((p) => ({ folder: p.folder, names: p.needs.map((d) => d.name).filter((n) => going.has(n) || suites.some((s) => s.name === n)) }))
    .filter((p) => p.names.length);
  return { plugins: lifted, tests: suites, moves, shared, behind };
}

/** Every path in `paths`, and every folder over one. */
export function tree(paths) {
  const all = new Set(paths);
  for (const p of paths) for (let d = posix.dirname(p); d !== "."; d = posix.dirname(d)) all.add(d);
  return all;
}

/** The paths of `there` (a tree) that `text`, the file at `path`, names
 *  outside its own package: by climbing out of its folder or its package's,
 *  or by copying into an image. */
export function outside(path, text, there) {
  const own = path.split("/").slice(0, 2).join("/");
  const climbs = [...text.matchAll(/(?:\.\.\/)+[A-Za-z0-9_.][A-Za-z0-9_./-]*/g)].map(([to]) =>
    [posix.dirname(path), own].map((from) => posix.join(from, to)).find((at) => there.has(at)),
  );
  const copies = /(^|\/)Dockerfile$/.test(path)
    ? [...text.matchAll(/^(?:COPY|ADD) (?!--from)(.+) \S+$/gm)].flatMap((m) => m[1].split(" ").filter((a) => !a.startsWith("--")))
    : [];
  return [...new Set([...climbs, ...copies])].filter((p) => p?.includes("/") && p !== own && !p.startsWith(`${own}/`));
}

/** What stops a plugin's group lifting: `{ path, needs, why }`, `path` the
 *  file that says so. */
export function problems({ groups }, all, paths = files(), text = read) {
  const found = [];
  const there = tree(paths);
  const owner = new Map(Object.entries(groups).flatMap(([g, { crates }]) => crates.map((c) => [`crates/${c}`, g])));
  const add = (path, needs, why) => found.push({ path, needs, why });
  const strays = (folder, group) => {
    for (const path of paths.filter((f) => f.startsWith(`${folder}/`) && !f.endsWith(".md") && !f.includes("/vendor/"))) {
      for (const needs of outside(path, text(path), there)) {
        const [kind, name] = needs.split("/");
        const its = kind === "plugins" && folder.startsWith("tests/") ? groupOf(groups, name) : owner.get(`${kind}/${name}`);
        if (its !== group) add(path, needs, "is outside its folder and its group's");
      }
    }
  };
  for (const [group, { tests = [] }] of Object.entries(groups)) for (const t of tests) strays(`tests/${t}`, group);
  for (const p of Object.values(all).filter(isPlugin)) {
    const group = groupOf(groups, posix.basename(p.folder));
    for (const { name } of p.needs) {
      const to = all[name];
      const at = `${p.folder}/Cargo.toml`;
      if (!to) add(at, name, "isn't a package here");
      else if (!isCrate(to)) add(at, to.folder, "isn't a library crate");
      else if (to.folder === "crates/server") add(at, to.folder, "is the server, reached over HTTP alone");
      else if (!to.published) add(at, to.folder, "isn't published");
      else if (owner.has(to.folder) && owner.get(to.folder) !== group) add(at, to.folder, `is the ${owner.get(to.folder)} group's`);
    }
    if (group) strays(p.folder, group);
  }
  return found;
}
