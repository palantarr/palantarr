// The Doctor's answer, a line at a time: each check is handed on as it
// arrives, not once the slowest has. Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { api } from '../lib/api.js';
import { placeOf } from '../lib/doctor-order.js';

globalThis.location = new URL('http://palantarr.localhost/');
globalThis.window = { location: globalThis.location };
globalThis.localStorage = { getItem: () => null, setItem() {}, removeItem() {} };
globalThis.sessionStorage = { getItem: () => null, setItem() {}, removeItem() {} };

/** A server whose Doctor answers `first`, then the rest once let. */
function server(first, rest) {
  let release;
  const held = new Promise((r) => { release = r; });
  const body = new ReadableStream({
    async start(c) {
      const bytes = new TextEncoder();
      c.enqueue(bytes.encode(first));
      await held;
      c.enqueue(bytes.encode(rest));
      c.close();
    },
  });
  globalThis.fetch = async () => new Response(body, { headers: { 'content-type': 'application/x-ndjson' } });
  return release;
}

test('each check is handed on as it arrives, then the whole report', async () => {
  const fast = { id: 'fast', label: 'Fast', ok: true, severity: 'warning', message: 'fine' };
  const slow = { id: 'slow', label: 'Slow', ok: false, severity: 'critical', message: 'late' };
  const done = { health: 'red', checked_at: '2026-12-08T00:00:00Z' };
  // A line split across chunks is read whole.
  const second = JSON.stringify(slow) + '\n' + JSON.stringify(done) + '\n';
  const release = server(JSON.stringify(fast) + '\n' + second.slice(0, 9), second.slice(9));

  const seen = [];
  let heardFast;
  const heard = new Promise((r) => { heardFast = r; });
  const report = api.doctor({ onCheck: (c) => { seen.push(c.id); if (c.id === 'fast') heardFast(); } });
  await heard;
  assert.deepEqual(seen, ['fast'], 'before the slow one has answered');
  release();
  assert.deepEqual(await report, { health: 'red', checks: [fast, slow], checked_at: done.checked_at });
  assert.deepEqual(seen, ['fast', 'slow']);
});

test('without onCheck, the whole report', async () => {
  const check = { id: 'a', label: 'A', ok: true, severity: 'warning', message: 'fine' };
  server(JSON.stringify(check) + '\n', JSON.stringify({ health: 'green', checked_at: 't' }) + '\n')();
  assert.deepEqual(await api.doctor(), { health: 'green', checks: [check], checked_at: 't' });
});

test('a check stands at the same place whatever order they finish in', () => {
  const checks = [
    { id: 'b', label: 'Bravo', ok: true },
    { id: 'w', label: 'Warned', ok: false, severity: 'warning' },
    { id: 'a', label: 'Alpha', ok: true },
    { id: 'c', label: 'Critical', ok: false, severity: 'critical' },
  ];
  const shown = (arrived) => arrived.reduce((s, c) => { s.splice(placeOf(s, c), 0, c); return s; }, []).map((c) => c.id);
  const want = ['c', 'w', 'a', 'b'];
  assert.deepEqual(shown(checks), want, 'failures first, then by label');
  assert.deepEqual(shown([...checks].reverse()), want);
  assert.deepEqual(shown([checks[2], checks[0], checks[3], checks[1]]), want);
});
