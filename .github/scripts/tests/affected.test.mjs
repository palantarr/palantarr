// What a change can affect (lib/affected.mjs): the crates it's in, those
// built on them, and those that read a file it changes; everything where
// that can't be told.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { affected, graph, here, reads, SHARED, unversioned, whollyTested } from '../lib/affected.mjs';
import { metadata, parts, shares, SHARES, usual } from '../lib/members.mjs';

const at = (name) => (name.startsWith('palantarr-plugin-') ? `plugins/${name.slice(17)}` : `crates/${name}`);
/** A workspace of `deps` (crate → [dependency or [dependency, kind]]) with the source `files`. */
function workspace(deps, files = {}, others = []) {
  const packages = Object.entries(deps).map(([name, on]) => ({
    name, id: name, manifest_path: `C:\\w\\${at(name).replaceAll('/', '\\')}\\Cargo.toml`, features: {},
    targets: [{ kind: ['lib'] }], dependencies: on.map((d) => [d].flat()).map(([n, kind = null]) => ({ name: n, kind })),
  }));
  const said = { packages, workspace_members: packages.map((p) => p.id), workspace_root: 'C:\\w' };
  return graph(said, (folder) => Object.entries(files).filter(([f]) => f.startsWith(`${folder}/`)), [...Object.keys(files), ...others]);
}
const of = (crates, changed, texts = {}) => affected({
  crates, changed, was: (p) => texts[p]?.[0], now: (p) => texts[p]?.[1],
}).crates;

test('a crate that changed, and all built on it: a test that uses one goes no further', () => {
  const w = workspace({ base: [], mid: ['base'], top: [['mid', 'build']], tester: [['base', 'dev']], 'on-tester': ['tester'], apart: [] });
  assert.deepEqual(of(w, ['crates/base/src/lib.rs']), ['base', 'mid', 'tester', 'top']);
  assert.deepEqual(of(w, ['crates/mid/README.md']), ['mid', 'top']);
  assert.deepEqual(of(w, ['crates/base/tests/it.rs']), ['base'], "its own tests are nobody else's");
});

test('tests that use each other end', () => {
  assert.deepEqual(of(workspace({ a: [['b', 'dev']], b: ['a'] }), ['crates/a/src/lib.rs']), ['a', 'b']);
});

test('what a crate keeps in its tests and opens in its code is its code', () => {
  const w = workspace({ probe: [], uses: ['probe'] }, { 'crates/probe/src/testing.rs': 'dir.join("tests/files")' });
  assert.deepEqual(of(w, ['crates/probe/tests/files/a.mkv']), ['probe', 'uses']);
  assert.deepEqual(of(w, ['crates/probe/tests/it.rs']), ['probe']);
});

test('a file outside a crate that it reads is its own, however the path is written', () => {
  for (const [source, file] of [
    ['include_str!("../../../registry/index.yaml")', 'registry/index.yaml'],
    ['concat!(env!("CARGO_MANIFEST_DIR"), "/../../deploy/dev/media.json")', 'deploy/dev/media.json'],
    ['format!("{}/../../web/demo/{name}.json", env!("CARGO_MANIFEST_DIR"))', 'web/demo/library.json'],
    ['PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs")', 'docs/page.md'],
    ['std::fs::read_to_string(repo().join("registry/index.yaml"))', 'registry/index.yaml'],
    ['let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");\nroot.join("web")', 'web/app.js'],
  ]) {
    const w = workspace({ reader: [], uses: ['reader'], apart: [] }, { 'crates/reader/src/lib.rs': source }, [file]);
    assert.deepEqual(of(w, [file]), ['reader', 'uses'], source);
    const t = workspace({ reader: [], uses: ['reader'] }, { 'crates/reader/tests/it.rs': source }, [file]);
    assert.deepEqual(of(t, [file]), ['reader'], `a test's: ${source}`);
  }
  assert.deepEqual(reads('crates/a/src/x.rs', 'bad("../{file}"); bad("../.."); up("/api/x/../../plugins")', 'crates/a'), []);
});

test('a plugin a test builds as a component is used by it, dependency or not', () => {
  const w = workspace({ 'palantarr-plugin-shelf': [], hosts: [], says: [] }, {
    'crates/hosts/tests/it.rs': 'components::build(&["shelf"])',
    'crates/says/tests/it.rs': 'assert_eq!(id, "shelf")',
  });
  assert.deepEqual(of(w, ['plugins/shelf/src/lib.rs']), ['hosts', 'palantarr-plugin-shelf']);
});

test('files no crate is built from affect none; one not understood, all', () => {
  const w = workspace({ a: [] });
  for (const p of ['docs/a.md', 'web/app.js', 'deploy/helm/x/values.yaml', 'CHANGELOG.md', 'compose.auth.yaml', '.github/workflows/pages.yml', '.github/scripts/tests/x.test.mjs']) {
    assert.deepEqual(of(w, [p]), [], p);
  }
  for (const p of ['odd.txt', 'other/odd.rs', 'rust-toolchain.toml', '.cargo/config.toml', '.github/scripts/ci.sh', '.github/workflows/ci.yml']) {
    assert.equal(of(w, ['docs/a.md', p]), 'all', p);
  }
});

test('a crate that is gone affects what is left only where that changed', () => {
  const w = workspace({ a: [] });
  assert.deepEqual(of(w, ['plugins/old/src/lib.rs', 'plugins/old/Cargo.toml'], { 'plugins/old/Cargo.toml': ['[package]', undefined] }), []);
});

test("palantarr's own version is no change to a crate; what it depends on is", () => {
  const root = (v, dep = '1') => `[workspace.package]\nversion = "${v}"\n\n[workspace.dependencies]\npalantarr-a = { path = "crates/a", version = "${v}" }\nserde = "${dep}"\n`;
  const own = (v) => `[dev-dependencies]\npalantarr-b = { path = "../b", version = "${v}" }\n`;
  const lock = (v, serde = '1.0.0') => `version = 4\n\n[[package]]\nname = "a"\nversion = "${v}"\n\n[[package]]\nname = "serde"\nversion = "${serde}"\nsource = "registry"\n`;
  const w = workspace({ a: [], b: ['a'] });
  const files = ['Cargo.toml', 'Cargo.lock', 'crates/a/Cargo.toml', 'CHANGELOG.md'];
  const bumped = { 'Cargo.toml': [root('1'), root('2')], 'Cargo.lock': [lock('1'), lock('2')], 'crates/a/Cargo.toml': [own('1'), own('2')] };
  assert.deepEqual(of(w, files, bumped), []);
  assert.equal(of(w, files, { ...bumped, 'Cargo.toml': [root('1'), root('2', '2')] }), 'all');
  assert.equal(of(w, files, { ...bumped, 'Cargo.lock': [lock('1'), lock('2', '1.0.1')] }), 'all');
  assert.deepEqual(of(w, ['crates/a/Cargo.toml'], { 'crates/a/Cargo.toml': [own('1'), `${own('1')}serde = "1"\n`] }), ['a', 'b']);
  assert.match(unversioned(root('1')), /serde = "1"/);
});

test('a score changed in the baseline is a change to its crate', () => {
  const row = (path, crap) => ({ path, name: 'f', crap });
  const w = workspace({ a: [], b: [] });
  const was = JSON.stringify([row('crates/a/src/x.rs', 40), row('crates/b/src/x.rs', 40)]);
  const now = JSON.stringify([row('crates/a/src/x.rs', 35), row('crates/b/src/x.rs', 40)]);
  assert.deepEqual(of(w, ['.github/crap.json'], { '.github/crap.json': [was, now] }), ['a']);
});

test("a crate's coverage is whole only where all it can affect was tested", () => {
  const w = workspace({ base: [], mid: ['base'], apart: [] });
  assert.deepEqual(whollyTested(w, ['base', 'apart']), ['apart']);
  assert.deepEqual(whollyTested(w, ['base', 'mid']), ['base', 'mid']);
});

test('the tests are shared out whole, between no more machines than they need', () => {
  const p = (name, tests) => ({ name, targets: Array(tests).fill({ kind: ['test'] }) });
  const all = [p('big', 20), ...Array.from({ length: 30 }, (_, i) => p(`c${i}`, 1))];
  const out = shares(all);
  assert.equal(out.length, SHARES);
  assert.deepEqual(out.flat().sort(), all.map((x) => x.name).sort());
  assert.equal(shares([p('c1', 1)], all).length, 1);
  assert.deepEqual(shares([], all), []);
});

// --- This repository ---

const said = metadata();
const crates = here(said);

test("what the jobs narrowed by this run with is what every crate is checked with", () => {
  const ci = readFileSync('.github/scripts/ci.sh', 'utf8');
  const narrowed = ['rust_lints', 'rust_hosted', 'rust_tests', 'other_case', 'rust_windows']
    .map((f) => ci.match(new RegExp(`^${f}\\(\\) \\{[\\s\\S]*?^\\}`, 'm'))[0]).join('\n');
  const scripts = new Set([...narrowed.matchAll(/(\.github\/scripts\/[\w./-]+\.(?:sh|mjs))/g)].map((m) => m[1]));
  scripts.delete('.github/scripts/check-lf.sh'); // the web job's, on every push
  assert.ok(scripts.size >= 3, [...scripts].join());
  for (const s of scripts) assert.match(s, SHARED, `${s} changed is every crate's`);
});

test('every tracked file is understood, or is every crate\'s', () => {
  const files = execFileSync('git', ['ls-files'], { encoding: 'utf8' }).split('\n').filter(Boolean);
  const all = files.filter((f) => !SHARED.test(f) && !/^Cargo\.(toml|lock)$/.test(f)
    && affected({ crates, changed: [f], was: () => undefined, now: () => undefined }).crates === 'all');
  assert.deepEqual(all, ['.editorconfig', '.gitattributes']);
});

test("the demo's answers, the reference pages and the index are some crate's", () => {
  for (const f of ['web/assets/demo/library.json', 'docs/developing/plugins/reference.md', 'docs/developing/palantarr/server-api.md', 'registry/index.yaml', 'deploy/dev/media.json']) {
    assert.notDeepEqual(of(crates, [f]).filter((n) => n !== 'palantarr-desktop'), [], f);
  }
});

test('everything is every part; what no crate is built from, only the comparisons', () => {
  assert.deepEqual(parts(said, 'all'), ['rust-lints', 'rust-hosted', ...Array.from({ length: SHARES }, (_, i) => `rust-tests-${i + 1}`), 'rust-plugins']);
  assert.deepEqual(parts(said, 'none'), ['rust-plugins']);
  assert.deepEqual(parts(said, 'palantarr-xml'), ['rust-lints', 'rust-tests-1', 'rust-plugins']);
  assert.deepEqual(shares(usual(said)).flat().sort(), usual(said).map((p) => p.name).sort());
});
