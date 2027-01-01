// The plugins a device takes from its server, as they're told. Run with
// `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { filesHidden, installedHere, takenLines, takenPanel } from '../lib/taken.js';

const status = (plugins, more = {}) => ({ following: 'http://palantarr.example:8080', error: null, sign_in: false, plugins: { asked: true, items: [], problem: null, ...plugins }, ...more });
const one = (name, running, progress = null) => ({ plugin: name.toLowerCase(), name, version: '1', running, progress });
const at = (step, done, error = null) => ({ step, done_bytes: done, total_bytes: 2_000_000, error });

test('nothing is said where no server is followed', () => {
  assert.deepEqual(takenLines({ following: null }), { lines: [], retry: false, again: 0 });
  assert.deepEqual(takenLines(null).lines, []);
});

test('one under way says how far it is, and is asked about again', () => {
  const { lines, retry, again } = takenLines(status({ items: [one('Library', false, at('Fetching', 500_000)), one('Search', true)] }));
  assert.equal(lines[0].text, 'Ready for offline: Search.');
  assert.match(lines[1].text, /^Fetching Library: .+ of .+ \(25%\)…$/);
  assert.equal(retry, false);
  assert.ok(again > 0);
  assert.equal(takenLines(status({ items: [one('Library', false, at('Starting', 2_000_000))] })).lines[0].text, 'Starting Library…');
});

test('one that failed says why, with Retry, and the one here still works', () => {
  const { lines, retry, again } = takenLines(status({ items: [one('Library', false, at('Fetching', 0, 'it stopped coming')), one('Search', true, at('Fetching', 0, 'HTTP 502'))] }));
  assert.deepEqual(lines.map((l) => l.tone), ['green', 'red', 'red']);
  assert.equal(lines[1].text, "Couldn't get Library: it stopped coming.");
  assert.equal(lines[2].text, "Couldn't get the new Search (the one here still works): HTTP 502.");
  assert.deepEqual([retry, again], [true, 0]);
});

test('waiting for the server, a server with none, and one that can\'t be asked each say so', () => {
  const waiting = takenLines(status({ asked: false }));
  assert.match(waiting.lines[0].text, /^Asking your server/);
  assert.ok(waiting.again > 0 && !waiting.retry);
  assert.equal(takenLines(status({})).lines[0].text, 'Your server has no pages that work offline.');
  const away = takenLines(status({ asked: false }, { error: 'palantarr.example unreachable' }));
  assert.deepEqual(away.lines.map((l) => l.text), ['Pages for offline wait for your server: palantarr.example unreachable.']);
  assert.equal(away.retry, true);
  const here = takenLines(status({ asked: false, items: [one('Library', true)] }, { error: 'palantarr.example unreachable' }));
  assert.deepEqual([here.lines.map((l) => l.text), here.retry], [['Ready for offline: Library.'], false], "what's here works: that the server is away is the sync's to say");
  const refused = takenLines(status({ problem: "palantarr.example doesn't let you keep things on a device" }));
  assert.match(refused.lines[0].text, /doesn't let you keep things/);
  assert.equal(refused.retry, true);
});

test('one the server offers is the user\'s to install, update and remove', () => {
  const tool = (more) => ({ ...one('Folders', false), on_request: true, ...more });
  const said = (more) => takenLines(status({ items: [tool(more)] })).lines;
  const [offered] = said({ offered: true });
  assert.match(offered.text, /^Folders is on your server/);
  assert.deepEqual(offered.does, { what: 'Install', plugin: 'folders', name: 'Folders' });
  const [here, newer] = said({ running: true, offered: true });
  assert.deepEqual([here.text, here.does], ['Folders is installed here.', { what: 'Remove', plugin: 'folders', name: 'Folders' }]);
  assert.deepEqual([newer.text, newer.does], ['Your server has another version of Folders.', { what: 'Update', plugin: 'folders', name: 'Folders' }]);
  const failed = said({ offered: true, progress: at('Fetching', 0, 'HTTP 502') });
  assert.deepEqual(failed.map((l) => [l.tone, l.does && l.does.what]), [['red', undefined], ['unknown', 'Install']]);
  const busy = takenLines(status({ items: [tool({ offered: true, progress: at('Fetching', 500_000) })] }));
  assert.deepEqual([busy.lines.length, busy.lines[0].does], [1, undefined], 'not asked for twice');
  assert.ok(busy.again > 0);
});

test("one for other programs' files, on a device that hides them, says so where it's installed", () => {
  const tool = { ...one('Folders', true), on_request: true, files_hidden: true };
  const { lines } = takenLines(status({ items: [tool] }));
  assert.equal(lines.length, 1);
  assert.equal(lines[0].tone, 'red');
  assert.match(lines[0].text, /^Folders can't see other programs' files on this device.*isn't kept/);
  assert.deepEqual(lines[0].does, { what: 'Remove', plugin: 'folders', name: 'Folders' });
  assert.equal(filesHidden(status({ items: [tool, one('Library', true)] })), lines[0].text);
  assert.equal(filesHidden(status({ items: [one('Library', true)] })), '');
  assert.equal(filesHidden(null), '');
});

test('which of them are installed here, so the page is drawn again as one comes or goes', () => {
  const tool = (running, progress = null) => ({ ...one('Folders', running, progress), on_request: true });
  assert.equal(installedHere(status({ items: [one('Library', true), tool(false, at('Fetching', 0))] })), '');
  assert.equal(installedHere(status({ items: [one('Library', true), tool(true)] })), 'folders');
  assert.equal(installedHere(null), '');
});

// --- The focus ---

class FakeNode {
  constructor(tag) { Object.assign(this, { tagName: tag.toUpperCase(), on: {}, children: [], dataset: {}, textContent: '' }); }
  setAttribute(k, v) { if (k.startsWith('data-')) this.dataset[k.slice(5)] = String(v); }
  addEventListener(k, f) { this.on[k] = f; }
  append(...c) { for (const x of c) this.children.push(typeof x === 'string' ? Object.assign(new FakeNode('text'), { textContent: x }) : x); }
  replaceChildren(...c) {
    if (this.all().includes(document.activeElement)) document.activeElement = document.body;
    this.children = c;
  }
  focus() { document.activeElement = this; }
  all() { return this.children.flatMap((c) => [c, ...c.all()]); }
  get text() { return this.textContent + this.children.map((c) => c.text).join(''); }
}

test('the focus stays by what was pressed, and then by its result', async () => {
  const body = new FakeNode('body');
  globalThis.document = { createElement: (tag) => new FakeNode(tag), body, activeElement: body };
  const offered = (more) => status({ items: [one('Library', true), { ...one('Folders', false), on_request: true, offered: true, ...more }] });
  const settled = () => new Promise((r) => { setTimeout(r, 0); });
  const focused = () => [document.activeElement.tagName, document.activeElement.text];
  const waits = {};
  const later = (name) => () => new Promise((r) => { waits[name] = r; });
  const panel = takenPanel({ status: async () => offered({}), take: later('take'), remove: async () => {}, confirm: later('confirm') });
  await settled();
  assert.equal(document.activeElement, body, 'never taken when it was elsewhere');
  const press = (text) => { const b = panel.all().find((n) => n.tagName === 'BUTTON' && n.text === text); b.focus(); b.on.click(); };

  press('Install');
  assert.deepEqual(focused(), ['DIV', 'Asking your server for it…']);
  waits.take(offered({ running: true, offered: false }));
  await settled();
  assert.deepEqual(focused(), ['BUTTON', 'Remove']);

  press('Remove');
  document.activeElement = body;
  waits.confirm(false);
  await settled();
  assert.deepEqual(focused(), ['BUTTON', 'Remove'], 'thought better of');
  press('Remove');
  waits.confirm(true);
  await settled();
  assert.deepEqual(focused(), ['BUTTON', 'Install']);

  // Moved away while it's under way: left there.
  press('Install');
  const other = new FakeNode('button');
  other.focus();
  waits.take(offered({ running: true, offered: false }));
  await settled();
  assert.equal(document.activeElement, other);
});

test('asked again once the server answers, a line that waited for it goes', async () => {
  const body = new FakeNode('body');
  globalThis.document = { createElement: (tag) => new FakeNode(tag), body, activeElement: body };
  const settled = () => new Promise((r) => { setTimeout(r, 0); });
  let s = status({ asked: false }, { sign_in: true });
  const panel = takenPanel({ status: async () => s });
  await settled();
  assert.match(panel.text, /wait for your server: sign in again/);
  s = status({ items: [one('Library', true)] });
  panel.again();
  await settled();
  assert.equal(panel.text, 'Ready for offline: Library.');
});
