// The Device folders page against a fake host and a minimal DOM: what it
// shows of a folder, and what its buttons do. Run with
// `node --test plugins/device-sync/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

class FakeElement {
  constructor(tag, attrs = {}, children = []) {
    this.tag = tag;
    this.attrs = attrs;
    this.replaceChildren(...[children].flat());
  }

  replaceChildren(...nodes) {
    if (this.children && this.contains(document.activeElement)) document.activeElement = null;
    this.children = nodes.filter(Boolean);
  }

  contains(node) { return node === this || this.children.some((c) => c.contains && c.contains(node)); }

  querySelectorAll(tag) { return this.all(tag); }

  get dataset() { return { at: this.attrs['data-at'] }; }

  focus() { if (frameFocused && !this.attrs.disabled) document.activeElement = this; }

  get textContent() {
    return [this.attrs?.text || '', ...this.children.map((c) => (typeof c === 'string' ? c : c.textContent))].join(' ');
  }

  all(tag) {
    return this.children.filter((c) => typeof c !== 'string').flatMap((c) => [...(c.tag === tag ? [c] : []), ...c.all(tag)]);
  }
}

let View;
let frameFocused = true;
globalThis.document = { activeElement: null, hasFocus: () => frameFocused };
globalThis.HTMLElement = FakeElement;
globalThis.customElements = { define: (_, cls) => { View = cls; } };
await import('../ui/device-sync.js');

const FILE = { title: 'Orbit', path: 'Orbit/orbit.mkv', step: 'Copying', done_bytes: 50, total_bytes: 200, why: null };
const FOLDER = { media_type: 'film', folder: '/films', error: null, placed: 2, placed_bytes: 30, files: [] };
const STATUS = { whom_for: 'Ada', error: null, folders: [FOLDER], unplaced: [], more: false };

async function shown(t, answers, confirmed = true, following = async () => null) {
  const asked = [];
  const view = new View();
  view.palantarr = {
    el: (tag, attrs, children) => new FakeElement(tag, attrs || {}, children || []),
    bytes: (n) => `${n} B`,
    failed: (message, e, retry) => new FakeElement('div', {}, [`${message}: ${e.message}`, new FakeElement('button', { text: 'Retry', onclick: retry })]),
    confirm: async () => confirmed,
    mediaTypes: async () => [{ id: 'film', name: 'Films' }],
    following,
    call: async (method, path, { body = {} } = {}) => {
      asked.push([method, path, ...Object.values(body)].join(' '));
      const answer = answers.shift();
      if (answer instanceof Error) throw answer;
      return answer;
    },
  };
  t.after(() => view.disconnectedCallback());
  await view.connectedCallback();
  return { view, asked, press: (text) => view.all('button').find((b) => b.attrs.text === text).attrs.onclick() };
}

test('a file shows its step, bytes and percent, and one that waits says why', async (t) => {
  const waiting = { ...FILE, path: 'Tides/tides.mkv', step: null, why: 'another file is there already' };
  const { view } = await shown(t, [{ ...STATUS, folders: [{ ...FOLDER, files: [FILE, waiting] }] }]);
  assert.match(view.textContent, /Copying · 50 B of 200 B · 25%/);
  assert.match(view.textContent, /Tides\/tides\.mkv.*Waiting: another file is there already/);
  assert.match(view.textContent, /Films · 2 file\(s\) placed · 30 B/);
  assert.equal(view.all('progress')[0].attrs.value, 50);
  assert.ok(view.all('button').some((b) => b.attrs.text === 'Retry'));
});

test('whose titles they are, and what replaced copies hold, are said', async (t) => {
  const { view, press } = await shown(t, [{ ...STATUS, whom_for: null }, { ...STATUS, folders: [{ ...FOLDER, recycled_bytes: 70 }] }]);
  assert.match(view.textContent, /one user per device/);
  assert.doesNotMatch(view.textContent, /Replaced copies/);
  await press('Sync now');
  assert.match(view.textContent, /What Ada keeps offline/);
  assert.match(view.textContent, /Replaced copies in \.palantarr-recycled hold 70 B/);
});

test('what replaced copies hold is said to be the least when some could not be read', async (t) => {
  const partly = { recycled_bytes: 70, recycled_unread: true };
  const { view } = await shown(t, [{ ...STATUS, folders: [{ ...FOLDER, ...partly }] }]);
  assert.match(view.textContent, /hold at least 70 B \(some couldn’t be read\)/);
  const none = await shown(t, [{ ...STATUS, folders: [{ ...FOLDER, ...partly, recycled_bytes: 0 }] }]);
  assert.match(none.view.textContent, /at least 0 B/);
  const own = await shown(t, [{ ...STATUS, folders: [], shared: [{ name: 'Saves', folder: '/saves', in_step: 4, waiting: [], ...partly }] }]);
  assert.match(own.view.textContent, /at least 70 B/);
});

test('syncing goes on while there is more, and is drawn as it goes', async (t) => {
  const { view, asked, press } = await shown(t, [
    STATUS, { ...STATUS, more: true, folders: [{ ...FOLDER, files: [FILE] }] }, { ...STATUS, folders: [{ ...FOLDER, placed: 3 }] },
  ]);
  assert.ok(!view.all('button').some((b) => b.attrs.text === 'Retry'), 'nothing waits');
  await press('Sync now');
  assert.deepEqual(asked, ['GET status', 'POST sync', 'POST sync']);
  assert.match(view.textContent, /3 file\(s\) placed/);
});

test('Sync now looks at the server first, once, and goes on when that fails', async (t) => {
  const looked = [];
  const following = async (how) => { if (how) { looked.push(how); throw new Error('unreachable'); } return null; };
  const { asked, press } = await shown(t, [STATUS, { ...STATUS, more: true }, STATUS], true, following);
  await press('Sync now');
  assert.deepEqual(looked, [{ look: true }]);
  assert.deepEqual(asked, ['GET status', 'POST sync', 'POST sync']);
});

test('a pass the job is making is asked after, not hammered', async (t) => {
  const more = { ...STATUS, more: true };
  const { asked, view, press } = await shown(t, [STATUS, more, more, more, STATUS]);
  const run = press('Sync now');
  await new Promise((r) => setTimeout(r, 100));
  assert.ok(asked.length <= 2, asked.join());
  view.disconnectedCallback();
  await run;
});

const SHARED = { name: 'Saves', folder: '/saves', error: null, emptied: false, in_step: 4, recycled_bytes: 0, waiting: [] };
const own = (more) => ({ ...STATUS, folders: [], shared: [{ ...SHARED, ...more }] });

test('whether what is here is on the server is said, so the device can sleep', async (t) => {
  t.mock.method(console, 'error', () => {});
  const server = { server: 'http://palantarr.example', pending: 0, uncounted: false, error: null };
  const text = async (more, is = {}) => (await shown(t, [own(more)], true, async () => ({ ...server, ...is }))).view.textContent;
  const safe = /this device can sleep/;
  assert.match(await text({}), safe);
  assert.match(await text({ unsent: 1 }, { pending: 2 }), /Not on your server yet: 3 change\(s\)\. Keep this device awake/);
  assert.match(await text({ unsent: 1 }, { error: 'it timed out' }), /1 change\(s\)\. It couldn’t be reached: it timed out/);
  assert.match((await shown(t, [{ ...own({ unsent: 1 }), whom_for: null }], true, async () => server)).view.textContent, /1 change\(s\)\. Press Sync now/);
  const titles = await shown(t, [{ ...own({}), error: 'kept.files not approved' }], true, async () => server);
  assert.match(titles.view.textContent, safe, 'that kept titles were refused is another matter');
  assert.match(titles.view.textContent, /Not everything was synced: kept/);
  assert.match(await text({}, { error: 'it timed out' }), safe, 'nothing is left to go');
  for (const [more, is] of [[{ error: 'gone' }], [{ waiting: [{ path: 'a', why: "it's a program", offers: [] }] }], [{}, { uncounted: true }]]) {
    assert.match(await text(more, is), /Not everything here is on your server/);
  }
  const both = [{ path: 'a', why: 'it changed on two devices', offers: [{ keep: 'this', said: "This device's", size: 5 }] }];
  assert.match(await text({ waiting: both }), safe, 'both are stored');
  const unread = await shown(t, [own({})], true, async () => { throw new Error('no answer'); });
  assert.match(unread.view.textContent, /couldn’t be read: no answer/);
  const alone = await shown(t, [own({})]);
  assert.doesNotMatch(alone.view.textContent, /your server/, 'none is followed');
});

test('a file changed on two devices offers both, and what is chosen is asked for', async (t) => {
  const offers = [{ keep: 'this', said: "This device's", size: 5 }, { keep: 'stored', said: "Another device's", size: 7, stored_at: '2026-01-02T03:04:05Z' }];
  const { view, asked, press } = await shown(t, [own({ waiting: [{ path: 'game/slot', why: 'it changed on two devices', offers }] }), own({})]);
  assert.match(view.textContent, /4 file\(s\) the same/);
  assert.match(view.textContent, /game\/slot.*it changed on two devices.*Keep: This device's \(5 B\).*Keep: Another device's \(7 B, stored /);
  await press("Keep: This device's (5 B)");
  assert.deepEqual(asked, ['GET status', 'POST choose Saves game/slot this']);
  assert.doesNotMatch(view.textContent, /Waiting/);
});

test('the focus stays where the keyboard left it as the page is drawn again', async (t) => {
  const offers = [{ keep: 'this', said: "This device's", size: 5 }, { keep: 'stored', said: "Another device's", size: 7 }];
  const conflict = own({ waiting: [{ path: 'game/slot', why: 'it changed on two devices', offers }] });
  const { view, press } = await shown(t, [conflict, conflict, own({})]);
  const focused = () => document.activeElement?.attrs.text;
  view.all('button').at(-1).focus();
  await view.read();
  assert.equal(focused(), "Keep: Another device's (7 B)");
  // The app's dialog has the focus: the place is kept for when it's back.
  frameFocused = false;
  view.draw(conflict);
  view.draw(conflict);
  frameFocused = true;
  view.draw(conflict);
  assert.equal(focused(), "Keep: Another device's (7 B)");
  await press("Keep: Another device's (7 B)");
  assert.equal(focused(), 'Sync now', 'the choice is gone: the page is still where it is');
  document.activeElement = null;
  view.draw(own({}));
  assert.equal(focused(), undefined, "never taken when it wasn't here");
});

test('deleting everywhere is confirmed', async (t) => {
  const waiting = [{ path: 'slot', why: "it's gone", offers: [{ keep: 'this', said: 'Delete everywhere', size: null }] }];
  const { asked, press } = await shown(t, [own({ waiting })], false);
  await press('Delete everywhere');
  assert.deepEqual(asked, ['GET status']);
});

test('a folder found empty can be started again', async (t) => {
  const { view, asked, press } = await shown(t, [own({ error: "it's empty now", emptied: true }), own({})]);
  assert.match(view.textContent, /Not synced: it's empty now/);
  await press('Start again');
  assert.deepEqual(asked, ['GET status', 'POST restart Saves']);
});

test('a folder refused, a file with no place and a pass that failed are all said', async (t) => {
  const { view, asked, press } = await shown(t, [
    { error: 'kept.files not approved', folders: [{ ...FOLDER, error: 'there is no such folder' }], unplaced: [{ name: 'Setup: setup.exe', why: "it's a program" }], more: false },
    STATUS,
  ]);
  for (const said of [/Nothing was synced: kept\.files not approved/, /Not synced: there is no such folder/, /setup\.exe.*it's a program/]) {
    assert.match(view.textContent, said);
  }
  await press('Retry');
  assert.deepEqual(asked, ['GET status', 'POST retry']);
});

test("a read that fails says so, and is tried again", async (t) => {
  const { view, press } = await shown(t, [new Error('offline'), { ...STATUS, folders: [] }]);
  assert.match(view.textContent, /Couldn't read the folders: offline/);
  await press('Retry');
  assert.match(view.textContent, /No folder is set/);
});
