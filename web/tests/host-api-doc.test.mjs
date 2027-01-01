// The host API's table in the plugin guide names every key the host gives
// a screen, and nothing it doesn't. Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

globalThis.location = new URL('http://palantarr.localhost/');
globalThis.window = { location: globalThis.location, addEventListener() {}, dispatchEvent() {} };
globalThis.localStorage = { getItem: () => null, setItem() {}, removeItem() {} };
globalThis.sessionStorage = { getItem: () => null, setItem() {}, removeItem() {} };
const { createHost } = await import('../lib/host.js');

/** The names in the guide's host API table: each row's first cell's. */
function documented() {
  const lines = readFileSync(new URL('../../docs/developing/plugins/ui-and-contributions.md', import.meta.url), 'utf8').split('\n');
  const start = lines.findIndex((l) => l.startsWith('| `version` |'));
  const names = new Set();
  for (let i = start; i < lines.length && lines[i].startsWith('|'); i += 1) {
    for (const m of lines[i].split('|')[1].matchAll(/`([A-Za-z]+)/g)) names.add(m[1]);
  }
  return names;
}

test("the guide's host API table is the host's keys", () => {
  const keys = Object.keys(createHost({ plugin: 'shelf' })).sort();
  assert.deepEqual([...documented()].sort(), keys);
});
