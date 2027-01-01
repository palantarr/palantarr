// The screens of the plugins of the server a device follows: what they ask,
// and what's shown when that server can't be reached.
// Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

class FakeNode {
  constructor(tag) { Object.assign(this, { tag, listeners: {}, children: [], text: '' }); }
  get textContent() { return this.text + this.children.map((c) => (typeof c === 'string' ? c : c.textContent)).join(''); }
  set textContent(t) { this.text = t; this.children = []; }
  setAttribute() {}
  addEventListener(k, f) { this.listeners[k] = f; }
  append(...c) { this.children.push(...c); }
  appendChild(c) { this.children.push(c); return c; }
  all() { return [this, ...this.children.filter((c) => typeof c !== 'string').flatMap((c) => c.all())]; }
}
globalThis.document = { createElement: (tag) => new FakeNode(tag), createTextNode: (t) => t };
globalThis.HTMLElement = FakeNode;
globalThis.location = new URL('http://device.example.com/');
globalThis.window = { location: globalThis.location, addEventListener() {}, dispatchEvent() {} };
globalThis.localStorage = { getItem: () => null, setItem() {}, removeItem() {} };
globalThis.sessionStorage = { getItem: () => null, setItem() {}, removeItem() {} };
const { createHost, importModule } = await import('../lib/host.js');
const { api, followedViews } = await import('../lib/api.js');
const { keptButNotOpened, onServer, partFailed, runHere, runsOn, screenFailed, widgetFailed } = await import('../lib/followed.js');

const SERVER = 'https://media.example.com';
const json = (body, status = 200) => new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });

/** Answers every call with `answer()`; the paths asked, in order. */
function answering(answer) {
  const asked = [];
  globalThis.fetch = async (url) => { asked.push(new URL(url, location).pathname); return answer(); };
  return asked;
}

/** The host of `desk`, a plugin of the server followed; `shelf` runs here. */
const theirs = (context) => createHost({
  plugin: 'desk', context, there: { views: followedViews, here: (id) => id === 'shelf' },
});

test('a plugin runs here unless a server followed runs it', () => {
  const plugins = [{ id: 'shelf' }, { id: 'desk', runs_on: SERVER }];
  assert.deepEqual(runHere(plugins).map((p) => p.id), ['shelf']);
  assert.equal(runsOn(plugins, 'desk'), SERVER);
  assert.equal(runsOn(plugins, 'shelf'), null);
});

test("a followed server's screen sees that server's library, search and calendar, not this device's", async () => {
  const asked = answering(() => json({ rows: [], results: [], entries: [], tags: [], failures: [] }));
  const host = theirs();
  await host.libraryPage({ q: 'a' });
  await host.search('a');
  await host.calendar('2026-01-01', '2026-02-01');
  await host.mediaTypes();
  await host.userTags();
  assert.deepEqual(asked, ['library/page', 'search', 'calendar', 'media-types', 'tags'].map((v) => `/api/v1/followed/${v}`));
});

test("it gets nothing of an item of this device's own, and its server's items' files", async () => {
  const asked = answering(() => json({ assets: [], items: [] }));
  const here = theirs({ plugin: 'shelf', media_type: 'book', item_id: 'b1' });
  for (const call of [() => here.itemAssets(), () => here.assetGrantUrl('f'), () => here.itemProgress(), () => here.saveItemProgress({})]) {
    await assert.rejects(call(), /this device's/);
  }
  assert.deepEqual(asked, []);
  await theirs({ plugin: 'desk', media_type: 'book', item_id: 'b1' }).itemAssets();
  assert.deepEqual(asked, ['/api/v1/downloads/desk/book/b1/assets']);
});

test('a call the server could not be asked says so, and that it needs it', async () => {
  answering(() => json({ error: "media.example.com can't be reached, so nothing was sent", needs_server: SERVER, sign_in: false }, 503));
  await assert.rejects(theirs().call('POST', 'request', { body: {} }), (e) => {
    assert.match(e.message, /nothing was sent/);
    assert.equal(e.needsServer, SERVER);
    assert.equal(e.signIn, false);
    return true;
  });
  await assert.rejects(api.pluginUi('desk', 'desk.js'), (e) => e.needsServer === SERVER);
});

test('a screen that needs its server says so, what still works, and offers Retry', (t) => {
  t.mock.method(console, 'error', () => {});
  const err = Object.assign(new Error("media.example.com can't be reached, and this needs it. What's kept here still opens in what runs on this device"), { needsServer: SERVER });
  let retried = 0;
  const shown = screenFailed('Requests', "desk couldn't load desk.js", err, () => { retried += 1; });
  assert.match(shown.textContent, /Requests needs media\.example\.com/);
  assert.match(shown.textContent, /kept here still opens in what runs on this device/);
  shown.all().find((n) => n.tag === 'button' && n.textContent === 'Retry').listeners.click();
  assert.equal(retried, 1);

  // A tile has room for a few words: the rest on hover.
  const tile = widgetFailed('Requests', err, () => { retried += 1; });
  assert.equal(tile.textContent, 'Needs media.example.com Retry');
  tile.all().find((n) => n.tag === 'button').listeners.click();
  assert.equal(retried, 2);
  assert.match(widgetFailed('Requests', new Error('HTTP 500'), () => {}).textContent, /^Requests: HTTP 500/);
});

test("the followed server's plugins are listed, one off there said to be", () => {
  const plugins = [{ id: 'here', name: 'Here' }, { id: 'desk', name: 'Desk', runs_on: SERVER, off: 'Off there.' }, { id: 'shelf', name: 'Shelf', runs_on: SERVER }];
  assert.equal(onServer(plugins, (p) => p.name).join(''), 'On media.example.com: Desk (off), Shelf');
  assert.deepEqual(onServer([{ id: 'here' }], (p) => p.name), []);
});

test("a part of a page that needs its server is a line in it, not the page's error", (t) => {
  t.mock.method(console, 'error', () => {});
  const err = Object.assign(new Error("media.example.com can't be reached"), { needsServer: SERVER, signIn: false });
  let retried = 0;
  const line = partFailed('Releases', '', err, () => { retried += 1; });
  assert.equal(line.textContent, "Releases needs media.example.com, which can't be reached. Retry");
  line.all().find((n) => n.tag === 'button').listeners.click();
  assert.equal(retried, 1);
  const out = partFailed('Releases', '', Object.assign(new Error(''), { needsServer: SERVER, signIn: true }), () => {});
  assert.equal(out.textContent, 'Releases needs you signed in to media.example.com again: Settings, This device. Retry');
  assert.match(partFailed('Releases', "desk couldn't load desk.js", new Error('HTTP 500'), () => {}).textContent, /couldn't load desk\.js.*HTTP 500/);
});

test("a kept title whose viewer needs the server: the file is here, the viewer isn't, and who can hand the file on", (t) => {
  t.mock.method(console, 'error', () => {});
  const err = Object.assign(new Error('media.example.com can\'t be reached'), { needsServer: SERVER, signIn: false });
  const plugins = [
    { id: 'desk', name: 'Desk', runs_on: SERVER, needs: [{ capability: 'kept.files' }] },
    { id: 'folders', name: 'Folders', needs: [{ capability: 'kept.files' }] },
  ];
  const said = keptButNotOpened('Held', 'Desk', plugins);
  const shown = screenFailed('Desk', "desk couldn't load desk.js", err, () => {}, said).textContent;
  assert.match(shown, /Held is kept on this device, but Desk, which opens it, runs on media\.example\.com\. That can't be reached, so it can't be opened here until it's back\./);
  assert.match(shown, /Folders can copy its files to a folder on this device, for other programs\./);
  assert.doesNotMatch(shown, /still (works|opens)/);

  // None here does that: nothing of it. A login over: said as that.
  const out = screenFailed('Desk', '', { ...err, needsServer: SERVER, signIn: true }, () => {}, keptButNotOpened('Held', 'Desk', plugins.slice(0, 1))).textContent;
  assert.match(out, /That wants you to sign in again \(Settings, This device\), so it can't be opened here until you do\./);
  assert.doesNotMatch(out, /folder/i);
});

test("a followed server's code never runs in the app itself", async () => {
  globalThis.fetch = async () => new Response('export const a = 1;', {
    headers: { 'content-type': 'text/plain', 'x-palantarr-runs-on': SERVER },
  });
  await assert.rejects(importModule('desk', 'in-app.js'), /no longer runs here/);
  // Framed, it's text for the sandbox.
  assert.equal(await theirs().moduleSource('in-app.js'), 'export const a = 1;');
});
