// A request the server never answers (busy, stopped, behind a dead proxy)
// neither fails nor logs: a game stayed on "Loading…" with nothing said.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { watcher } from '../lib/el.js';
import { waitingLine } from '../lib/waiting.js';

/** A watcher with its clock and log in hand. */
function rig() {
  const timers = new Set();
  let now = 0;
  const logged = [];
  const shown = [];
  const w = watcher({
    slowMs: 10_000,
    now: () => now,
    later: (fn, ms) => { const t = { fn, at: now + ms }; timers.add(t); return t; },
    cancel: (t) => timers.delete(t),
    warn: (m) => logged.push(m),
  });
  w.onChange((slow) => shown.push(slow.map((s) => s.what)));
  const pass = (ms) => {
    now += ms;
    for (const t of [...timers]) if (t.at <= now) { timers.delete(t); t.fn(); }
  };
  return { w, logged, shown, pass };
}

test('one unanswered for long is logged and shown, until it answers', async () => {
  const { w, logged, shown, pass } = rig();
  let answer;
  const got = w.watch('GET /plugins/a/ui/a.js', new Promise((r) => { answer = r; }));
  pass(9_000);
  assert.deepEqual([logged, shown], [[], []]);
  pass(1_000);
  assert.match(logged[0], /GET \/plugins\/a\/ui\/a\.js.*10 s/);
  assert.deepEqual(shown, [['GET /plugins/a/ui/a.js']]);
  answer('here');
  assert.equal(await got, 'here');
  assert.deepEqual(shown.at(-1), []);
  assert.match(logged[1], /answered after 10 s/);
});

test('one that answers in time says nothing, and a failure is passed on', async () => {
  const { w, logged, shown, pass } = rig();
  await w.watch('GET /me', Promise.resolve(1));
  await assert.rejects(w.watch('GET /me', Promise.reject(new Error('gone'))), /gone/);
  pass(60_000);
  assert.deepEqual([logged, shown], [[], []]);
});

test('one that takes its time by nature is logged, not shown', () => {
  const { w, logged, shown, pass } = rig();
  w.watch('POST /plugins/a/jobs/scan/run', new Promise(() => {}), { show: false });
  pass(10_000);
  assert.equal(logged.length, 1);
  assert.deepEqual(shown, []);
});

test("what's waited for may be something else than the server, and is said as that", async () => {
  const logged = [];
  let late;
  const w = watcher({ waiting: 'no progress', done: 'moved on', now: () => 0, later: (fn) => { late = fn; }, cancel: () => {}, warn: (m) => logged.push(m) });
  let settle;
  const got = w.watch('unpacking', new Promise((r) => { settle = r; }));
  late();
  settle();
  await got;
  assert.deepEqual(logged, ['unpacking: no progress after 0 s, still waiting', 'unpacking: moved on after 0 s']);
});

test('the line says how long, and of how many', () => {
  assert.equal(waitingLine([], 0), '');
  assert.equal(waitingLine([{ since: 0 }], 12_400), 'The server hasn\'t answered for 12 s. Still waiting…');
  assert.equal(waitingLine([{ since: 5_000 }, { since: 0 }], 20_000), 'The server hasn\'t answered 2 requests, the longest for 20 s. Still waiting…');
});
