// Every member of the workspace is compiled by the checks, on Linux too, or
// is named as one that can't be.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { others } from '../lib/members.mjs';

const workspace = (usual, rest) => ({
  packages: [...usual, ...rest, 'from-elsewhere'].map((name) => ({ name, id: `path+${name}` })),
  workspace_members: [...usual, ...rest].map((name) => `path+${name}`),
  workspace_default_members: usual.map((name) => `path+${name}`),
});
const script = (name) => readFileSync(new URL(`../${name}`, import.meta.url), 'utf8');

test('a member a plain build leaves out is compiled beside it, whatever it is', () => {
  assert.deepEqual(others(workspace(['shelf'], ['shelf-live', 'odd']), {}), ['odd', 'shelf-live']);
});

test("one that can't be is left out by its name, with why", () => {
  assert.deepEqual(others(workspace(['shelf'], ['app', 'shelf-live']), { app: 'needs a window' }), ['shelf-live']);
});

test('a name that is left out for nothing fails', () => {
  assert.throws(() => others(workspace(['shelf'], []), { app: 'needs a window' }), /app/);
  assert.throws(() => others(workspace(['shelf'], []), { shelf: 'needs a window' }), /shelf/);
});

test("the checks compile them all: linted by the job, and on Linux whatever machine it's on", () => {
  // Kept first: a list that failed inside a step's own line would be no list.
  assert.match(script('ci.sh'), /others="\$\(other_members\)"/);
  assert.match(script('ci.sh'), /cargo clippy --locked \$others --all-targets --all-features -- -D warnings/);
  const crap = script('crap.sh');
  const container = crap.slice(crap.indexOf('\nelse\n'));
  assert.match(crap, /OTHERS="\$\(other_members\)"/);
  assert.match(container, /cargo \S+ --locked .*--all-targets --all-features \$OTHERS/);
});

test("the desktop app's tests run on Linux too, in its build image where the machine isn't one", () => {
  const desktop = script('ci.sh').match(/^desktop\(\) \{[\s\S]*?^\}/m)[0];
  assert.match(desktop, /\[ "\$\(uname -s\)" = Linux \] \|\|\n? *step bash desktop\/linux\/in-image\.sh 'cargo test --locked -p palantarr-desktop'/);
  // Its own tests build plugins as components.
  assert.match(readFileSync('desktop/linux.Dockerfile', 'utf8'), /rustup target add wasm32-wasip2/);
});

test('a test of what the types are written out as is run by its name: no other run has that feature', () => {
  const ci = script('ci.sh');
  const found = readdirSync('crates').flatMap((crate) => {
    const dir = `crates/${crate}/tests`;
    const files = existsSync(dir) ? readdirSync(dir).filter((f) => f.endsWith('.rs')) : [];
    return files.filter((f) => readFileSync(`${dir}/${f}`, 'utf8').includes('#![cfg(feature = "schema")]')).map((f) => [crate, f.slice(0, -3)]);
  });
  assert.ok(found.length >= 4, `${found.length} found`);
  for (const [crate, name] of found) {
    const line = ci.split('\n').find((l) => l.includes(`cargo test --locked -p palantarr-${crate} --features schema`)) || '';
    assert.match(line, new RegExp(`--test ${name}( |$)`), `crates/${crate}/tests/${name}.rs isn't run by ci.sh`);
  }
});
