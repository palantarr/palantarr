// The server's log: which lines its page shows, in what order and words, and
// how it's followed past a break. Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

import { followLog } from '../lib/api.js';
import { MOST, SERVER, lineOf, shown, withMore, wordsOf } from '../lib/log-lines.js';

globalThis.location = new URL('http://palantarr.localhost/');
globalThis.window = { location: globalThis.location };
globalThis.localStorage = { getItem: () => null, setItem() {}, removeItem() {} };
globalThis.sessionStorage = { getItem: () => null, setItem() {}, removeItem() {} };

const entry = (id, more = {}) => ({ id, at: `2026-12-28T09:00:${String(id).padStart(2, '0')}Z`, level: 'info', message: `m${id}`, fields: {}, news: false, ...more });
const name = (id) => id.toUpperCase();
const by = (more) => ({ show: 'all', plugin: '', text: '', ...more });

test('the newest first, by when it was logged, and no more than the page holds', () => {
  const late = entry(4, { at: '2026-12-28T09:00:01Z' }); // a plugin's, told after
  assert.deepEqual(withMore([entry(3), entry(1)], [late, entry(5)]).map((e) => e.id), [5, 3, 4, 1]);
  const many = Array.from({ length: MOST + 10 }, (_, i) => entry(i, { at: '2026-12-28T09:00:00Z' }));
  const kept = withMore([], many);
  assert.deepEqual([kept.length, kept[0].id], [MOST, MOST + 9]);
});

test('what is shown: by level, by plugin and by words, all of them together', () => {
  const all = [
    entry(1, { news: true }),
    entry(2, { level: 'warn', news: true, plugin: 'books', message: 'The feed is down', fields: { error: 'timed out' } }),
    entry(3, { level: 'error', news: true }),
    entry(4, { plugin: 'books' }),
  ];
  const ids = (b) => all.filter((e) => shown(e, by(b), name)).map((e) => e.id);
  assert.deepEqual(ids({}), [1, 2, 3, 4]);
  assert.deepEqual(ids({ show: 'news' }), [1, 2, 3]);
  assert.deepEqual(ids({ show: 'warn' }), [2, 3]);
  assert.deepEqual(ids({ show: 'error' }), [3]);
  assert.deepEqual(ids({ plugin: 'books' }), [2, 4]);
  assert.deepEqual(ids({ plugin: SERVER }), [1, 3]);
  assert.deepEqual(ids({ text: 'FEED timed' }), [2], 'in any of what it says');
  assert.deepEqual(ids({ text: 'books' }), [2, 4], 'its name as shown');
  assert.deepEqual(ids({ show: 'error', plugin: 'books' }), []);
});

test("an administrator's act reads as a sentence, and a line copies whole", () => {
  const act = entry(1, { message: 'audit', fields: { audit: 'true', actor: 'ada', action: 'plugin.install', target_kind: 'plugin', target_id: 'calendar', detail: 'version=1' } });
  assert.deepEqual(wordsOf(act), { text: 'ada: plugin.install, plugin calendar', more: 'version=1' });
  const warned = entry(2, { level: 'warn', plugin: 'books', message: 'not read', fields: { error: 'timed out', file: 'a.epub', empty: '' } });
  assert.equal(lineOf(warned, name), '2026-12-28T09:00:02Z  Warning  BOOKS  not read (error: timed out · file: a.epub)');
});

test("the demo's log has every kind of line the page shows", () => {
  const { entries } = JSON.parse(readFileSync(new URL('../assets/demo/log.json', import.meta.url), 'utf8'));
  for (const show of ['news', 'warn', 'error']) assert.ok(entries.some((e) => shown(e, by({ show }), name)), show);
  assert.ok(entries.some((e) => !e.news) && entries.some((e) => e.fields.audit === 'true'));
});

/** The browser's event streams, as the test has them go. */
function streams(t) {
  const opened = [];
  globalThis.EventSource = class {
    static CLOSED = 2;
    constructor(url) { this.url = url; this.readyState = 0; opened.push(this); }
    close() { this.readyState = 2; this.closed = true; }
  };
  t.mock.timers.enable({ apis: ['setTimeout'] });
  t.mock.method(console, 'error', () => {});
  return opened;
}
const settled = () => new Promise((r) => { setImmediate(r); });

test('followed past a server that stops answering, and ended by one that refuses', async (t) => {
  const opened = streams(t);
  let up = false;
  globalThis.fetch = async () => { if (!up) throw new TypeError('refused'); return Response.json({ service: 'palantarr-server' }); };
  const seen = [];
  const stop = followLog({ onEntries: (b) => seen.push(b.entries.length), onBreak: () => seen.push('break'), onEnd: () => seen.push('end') });
  const last = () => opened[opened.length - 1];
  const fails = async (state) => { last().readyState = state; last().onerror(); for (let i = 0; i < 5; i += 1) await settled(); };
  last().onmessage({ data: JSON.stringify({ entries: [1, 2] }) });
  await fails(0);
  assert.equal(opened.length, 1, 'the browser asks again itself');
  for (let i = 0; i < 3; i += 1) { await fails(2); t.mock.timers.tick(3000); }
  assert.equal(opened.length, 4, 'a gateway without its server is asked until it has one');
  up = true;
  await fails(2);
  t.mock.timers.tick(3000);
  assert.ok(!seen.includes('end'), 'it may have just come back');
  await fails(2);
  assert.deepEqual([seen[0], seen.at(-1)], [2, 'end']);
  stop();
  assert.ok(last().closed);
});
