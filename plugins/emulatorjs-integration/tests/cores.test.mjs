import { test } from 'node:test';
import assert from 'node:assert/strict';

import { aborted, ready } from '../ui/cores.js';

/** A server answering each call with the next of `states`. */
const server = (...states) => {
  const calls = [];
  return { calls, call: async (method, path) => { calls.push(`${method} ${path}`); return states.shift(); } };
};
const at = 'cores/a-wasm.data';

test('a core that is there is read at once', async () => {
  const host = server({ held: true });
  await ready(host, at);
  assert.deepEqual(host.calls, [`GET core/${at}`]);
});

test('one that is not is fetched, saying how far, until it is', async () => {
  const host = server({ held: false }, { fetching: true, got: 0, size: 9 }, { fetching: true, got: 4, size: 9 }, { held: true, got: 9, size: 9 });
  const said = [];
  await ready(host, at, (got, size) => said.push([got, size]), async () => {});
  assert.deepEqual(said, [[0, 9], [4, 9]]);
  assert.deepEqual(host.calls.map((c) => c.split(' ')[0]), ['GET', 'POST', 'GET', 'GET']);
});

test('one that failed is tried again, and says why if it fails again', async () => {
  const host = server({ held: false, failed: 'before' }, { fetching: true, got: 0, size: 9 }, { held: false, failed: 'HTTP 404' });
  await assert.rejects(ready(host, at, () => {}, async () => {}), /HTTP 404/);
});

test('a core that aborts is told from any other error on the page', () => {
  const why = 'RuntimeError: Aborted(). Build with -sASSERTIONS for more info.';
  assert.equal(aborted({ message: `Uncaught ${why}`, error: null }), true, 'in a worker, whose error the page is not given');
  assert.equal(aborted({ reason: new WebAssembly.RuntimeError('Aborted(OOM)') }), true, 'in a promise');
  assert.equal(aborted({ message: 'Uncaught RuntimeError: null function' }), false, 'its own handler may take it');
  assert.equal(aborted({ reason: new TypeError('Failed to fetch') }), false);
});

test('one an admin has not approved says so', async () => {
  const host = { call: async () => { throw new Error("cores isn't approved yet"); } };
  await assert.rejects(ready(host, at), /isn't approved yet/);
});
