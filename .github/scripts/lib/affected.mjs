// Which of the workspace's crates a change can affect: those changed, those
// that depend on them, and those whose code or tests read a file that
// changed outside them. What CI's Rust checks run for (code-changed.sh,
// ci.sh --changed).
//
//   node .github/scripts/lib/affected.mjs <base>   `crates=` all, none or their names,
//                                                  `release=` whether the version changed
//
// Since <base> is the files as they are here, committed or not. Everything is
// affected by a file this doesn't understand, and by what every crate is
// built or checked with.
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { posix } from 'node:path';
import { pathToFileURL } from 'node:url';
import { metadata } from './members.mjs';

/** What every crate is built, tested or chosen with. */
export const SHARED = /^(rust-toolchain|clippy|rustfmt)\.toml$|^\.cargo\/|^\.github\/workflows\/ci\.yml$|^\.github\/scripts\/((ci|crap|code-changed|last-tested|fmt|other-case|plugins)\.(sh|mjs)|lib\/(affected|members|step)\.(sh|mjs))$/;
/** What no crate is built from: one that reads any of it says so in its
 *  code. The checks that compare it with the plugins always run. */
const APART = /^(docs|web|deploy|assets|registry|examples|tools|tests\/e2e|\.github|\.githooks)\/|^[^/]+\.md$|^LICENSE|^compose[^/]*\.yaml$|^(\.env\.example|docker-bake\.hcl|palantarr\.sh|deny\.toml|\.gitignore|\.dockerignore)$/;
const BASELINE = '.github/crap.json';

const inside = (path, folder) => path === folder || path.startsWith(`${folder}/`);
/** Whether a crate's file is only its own tests', never part of what its dependents build. */
const ownTest = (path, folder) => /^(tests|benches|examples)\//.test(path.slice(folder.length + 1));

/** Cargo.toml's text with palantarr's own version left out. */
export function unversioned(toml) {
  return toml.replace(/^version = "[^"]*"$/gm, 'version').replace(/^(palantarr-.*\bversion = )"[^"]*"/gm, '$1');
}
/** Cargo.lock's packages from elsewhere: the workspace's own are its manifests'. */
const locked = (text) => text.split('[[package]]').filter((p) => /^source = /m.test(p)).sort().join('');

/** What a source file could read outside its crate (`folder`), by the paths
 *  written in it: files or folders, whether or not they exist. */
export function reads(path, text, folder) {
  const found = new Set();
  // A path up and out: beside the file (include_str!, #[path]), or from the
  // crate's folder. One filled in later is the folder that is in.
  for (const [, before, up, rest] of text.matchAll(/"(\{\}\/|\/)?((?:\.\.\/)+)([^"\n]+)/g)) {
    if (/^\.*$/.test(rest) || (rest.startsWith('{') && before !== '{}/')) continue;
    const named = rest.includes('{') ? posix.dirname(rest.split('{')[0] + '_') : rest;
    for (const from of [posix.dirname(path), folder]) {
      const to = posix.join(from, up, named);
      if (!to.startsWith('..') && !inside(to, folder)) found.add(to);
    }
  }
  // Or from the repository's root, by its name here; a look for a folder
  // there reads nothing in it.
  const roots = [...text.matchAll(/\blet (\w+) = (?:[\w:]*\brepo\(\)|[^;]*CARGO_MANIFEST_DIR"\)[^;]*"\/?(?:\.\.\/)*\.\.")/g)].map((m) => m[1]);
  const root = new RegExp(`\\b(?:${['repo\\(\\)', ...roots].join('|')})\\s*\\.join\\("([^"\\n]+)"\\)(?!\\.is_(?:dir|file)\\(\\))`, 'g');
  for (const [, to] of text.matchAll(root)) found.add(to);
  return [...found];
}
/** The plugins a source file has built as components, by their crates' names. */
const components = (text, names) => !/\bcomponents?(::|\()/.test(text) ? []
  : [...text.matchAll(/"([a-z0-9-]+)"/g)].map((m) => `palantarr-plugin-${m[1]}`).filter((n) => names.has(n));

/** The workspace as a graph: each crate's folder, its dependents and what it
 *  reads, `own` where only its own tests do. `sources(folder)` is its .rs
 *  files, as [path, text]; `files`, every path there is or was. */
export function graph(said, sources, files) {
  const there = new Set(files.flatMap((f) => f.split('/').map((_, i, parts) => parts.slice(0, i + 1).join('/'))));
  const members = said.packages.filter((p) => said.workspace_members.includes(p.id));
  const root = said.workspace_root.replaceAll('\\', '/');
  const crates = new Map(members.map((p) => {
    const folder = posix.relative(root, posix.dirname(p.manifest_path.replaceAll('\\', '/')));
    return [p.name, { folder, dependents: [], reads: [], opened: [] }];
  }));
  for (const p of members) {
    const { folder } = crates.get(p.name);
    for (const d of p.dependencies) crates.get(d.name)?.dependents.push({ name: p.name, own: d.kind === 'dev' });
    for (const [path, text] of sources(folder)) {
      const own = ownTest(path, folder);
      for (const at of reads(path, text, folder)) if (there.has(at)) crates.get(p.name).reads.push({ at, own });
      for (const name of components(text, crates)) if (name !== p.name) crates.get(name).dependents.push({ name: p.name, own });
      // A crate's code may open what its tests keep, for whoever calls it.
      if (!own) for (const [, at] of text.matchAll(/"\/?(tests[^"{\n]*)/g)) crates.get(p.name).opened.push(`${folder}/${at.replace(/\/$/, '')}`);
    }
  }
  return crates;
}

/** `start` ([name, own]) and every crate they can affect. */
export function reach(crates, start) {
  const whole = new Set();
  const all = new Set();
  const visit = (name, own) => {
    all.add(name);
    if (own || whole.has(name)) return;
    whole.add(name);
    for (const d of crates.get(name).dependents) visit(d.name, d.own);
  };
  for (const [name, own] of start) visit(name, own);
  return all;
}

/** The crates `changed` (paths) can affect: their names in order, or 'all'.
 *  `was` and `now` give a file's text before and since, or undefined. */
export function affected({ crates, changed, was, now }) {
  const start = [];
  const same = (path, how) => was(path) !== undefined && now(path) !== undefined && how(was(path)) === how(now(path));
  const touch = (path) => {
    for (const [name, c] of crates) {
      if (inside(path, c.folder)) start.push([name, ownTest(path, c.folder) && !c.opened.some((at) => path.startsWith(at))]);
      for (const r of c.reads) if (inside(path, r.at)) start.push([name, r.own]);
    }
  };
  for (const path of changed) {
    if (SHARED.test(path)) return { crates: 'all', why: path };
    if (path === 'Cargo.lock') {
      if (!same(path, locked)) return { crates: 'all', why: path };
    } else if (path === 'Cargo.toml') {
      if (!same(path, unversioned)) return { crates: 'all', why: path };
    } else if (path.endsWith('/Cargo.toml') && same(path, unversioned)) {
      continue;
    } else if (path === BASELINE) {
      const rows = (text) => new Set(JSON.parse(text ?? '[]').map((r) => JSON.stringify(r)));
      const [before, since] = [rows(was(path)), rows(now(path))];
      for (const r of [...before, ...since]) if (!(before.has(r) && since.has(r))) touch(JSON.parse(r).path);
    } else {
      touch(path);
      const folder = path.split('/').slice(0, 2).join('/');
      const known = APART.test(path) || [...crates.values()].some((c) => inside(path, c.folder))
        || was(`${folder}/Cargo.toml`) !== undefined; // a crate that is gone
      if (!known) return { crates: 'all', why: path };
    }
  }
  return { crates: [...reach(crates, start)].sort() };
}

/** Of the crates tested, `names`, those whose every test ran: all they can affect are among them. */
export const whollyTested = (crates, names) => names.filter((n) => [...reach(crates, [[n, false]])].every((r) => names.includes(r)));

const git = (...args) => execFileSync('git', args, { encoding: 'utf8', maxBuffer: 1 << 28, stdio: ['ignore', 'pipe', 'ignore'] });
const lines = (text) => text.split('\n').filter(Boolean);

/** This repository's graph, with what's `gone` from it still read. */
export function here(said = metadata(), gone = []) {
  const files = lines(git('ls-files', '-co', '--exclude-standard'));
  const rust = files.filter((f) => f.endsWith('.rs') && existsSync(f));
  return graph(said, (folder) => rust.filter((f) => inside(f, folder)).map((f) => [f, readFileSync(f, 'utf8')]), [...files, ...gone]);
}

function main(base) {
  const changed = [...new Set([...lines(git('diff', '--name-only', '--no-renames', base)), ...lines(git('ls-files', '-o', '--exclude-standard'))])];
  const was = (path) => { try { return git('show', `${base}:${path}`); } catch { return undefined; } };
  const now = (path) => (existsSync(path) ? readFileSync(path, 'utf8').replaceAll('\r\n', '\n') : undefined);
  const { crates, why } = affected({ crates: here(metadata(), changed), changed, was, now });
  const version = (toml) => toml?.match(/^version = "([^"]*)"$/m)?.[1];
  console.log(`crates=${why ? crates : crates.join(' ') || 'none'}`);
  console.log(`release=${version(was('Cargo.toml')) !== version(now('Cargo.toml'))}`);
  console.error(why ? `   every crate: ${why} changed` : `   ${crates.length} crates affected by ${changed.length} files`);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) main(process.argv[2]);
