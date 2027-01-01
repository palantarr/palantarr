// The demo (lib/demo.js, behind lib/api.js): what a visitor changes shows for
// their visit, kept in the tab and nowhere else; its built media open; and
// what needs a server says so.
// Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';

/** A browser's Storage over a Map, or one that refuses every write. */
function storage({ full = false } = {}) {
  const values = new Map();
  return {
    values,
    getItem: (k) => values.get(k) ?? null,
    setItem: (k, v) => { if (full) throw new Error('full'); values.set(k, String(v)); },
    removeItem: (k) => values.delete(k),
    key: (n) => [...values.keys()][n] ?? null,
    get length() { return values.size; },
  };
}

const FILES = new URL('../assets/demo/', import.meta.url).href;
/** What the Pages build makes (.github/scripts/demo-media.mjs), in small. */
const INDEX = {
  items: {
    'demo-books:book:b4': {
      note: 'Opens here: a test edition.',
      assets: [{ id: 'time.epub', filename: 'time.epub', role: 'primary', content_type: 'application/epub+zip', size_bytes: 3, file: 'demo-books/b4/time.epub' }],
    },
    'demo-films-music:movie:f4': {
      note: 'A recording of it opens here.',
      asset_types: ['application/x-example-disc'],
      assets: [],
      recording: { file: 'demo-films-music/f4/a%20disc.webm', needs: 'A server of your own.' },
    },
  },
  ui: ['emulatorjs-integration/data/emulator.min.js'],
};

globalThis.window = { __PALANTARR_ENV__: { instanceUrl: 'https://elsewhere.example' } };
globalThis.location = { search: '?demo=1', origin: 'https://pages.example', href: 'https://pages.example/palantarr/app.html?demo=1' };
globalThis.localStorage = storage();
let built = true;
const asked = [];
globalThis.fetch = async (url) => {
  asked.push(String(url));
  assert.ok(String(url).startsWith(FILES), `the demo asks for its own files only: ${url}`);
  const path = String(url).slice(FILES.length);
  if (path === 'media/index.json') return built ? Response.json(INDEX) : new Response('', { status: 404 });
  if (path.startsWith('media/')) return new Response(path);
  try { return new Response(await readFile(new URL(url)), { headers: { 'content-type': path.endsWith('.js') ? 'text/javascript' : 'application/json' } }); } catch { return new Response('', { status: 404 }); }
};

let visits = 0;
/** The app as a visitor opens it: a new page, on `session` (a new tab's, or the last one's: a reload). */
async function visit(session = storage()) {
  globalThis.sessionStorage = session;
  // api.js anew; the demo's own module is told to read the tab again.
  const [api, demo] = [await import(`../lib/api.js?visit=${++visits}`), await import('../lib/demo.js')];
  demo.reopen();
  return { ...api, session };
}
const book = { plugin: 'demo-books', media_type: 'book', id: 'b4' };
const place = ['demo-books', 'book', 'b4'];
const requests = (api, method, path, body) => api.pluginApp('palantarr-requests', method, path, null, body);

test('a change shows for the visit, through a reload, and not in a new one', async () => {
  const { api, session } = await visit();
  assert.deepEqual(await api.settings(), { start_page: 'calendar' });
  assert.deepEqual(await api.patchSettings({ theme: 'dark', start_page: null }), { theme: 'dark' });
  assert.deepEqual(await api.settings(), { theme: 'dark' });
  assert.deepEqual(await (await visit(session)).api.settings(), { theme: 'dark' }, 'reloaded');
  assert.deepEqual(await (await visit()).api.settings(), { start_page: 'calendar' }, 'a new visit');
  assert.equal(localStorage.values.size, 0, 'nothing kept past the visit');
});

test('changes made at once are all kept, and a tab whose storage is full keeps them in memory', async (t) => {
  t.mock.method(console, 'warn', () => {});
  const { api } = await visit(storage({ full: true }));
  await Promise.all([api.patchSettings({ a: 1 }), api.patchSettings({ b: 2 })]);
  assert.deepEqual(await api.settings(), { start_page: 'calendar', a: 1, b: 2 });
});

test('leaving the demo forgets the visit', async () => {
  const { api, exitDemo, session } = await visit();
  await api.patchSettings({ theme: 'dark' });
  exitDemo();
  assert.equal(session.values.size, 0);
  assert.deepEqual(await (await visit(session)).api.settings(), { start_page: 'calendar' });
});

test('what this browser remembers is the visit\'s too', async () => {
  const { browserStore, session } = await visit();
  assert.equal(browserStore(), session);
});

test('where they got to is read back, and is on the library\'s shelf of what\'s under way', async () => {
  const { api } = await visit();
  const saved = await api.saveItemProgress('demo-books', 'audiobook', 'a2', { position: 0.5, cursor: '7' });
  assert.deepEqual(saved, { updated: ['demo-books'], failures: [] });
  const { items } = await api.itemProgress('demo-books', 'audiobook', 'a2');
  assert.deepEqual(items.map((p) => [p.position, p.cursor, p.finished]), [[0.5, '7', false]]);
  assert.deepEqual((await api.itemProgress('demo-books', 'book', 'b9')).items, []);
  const under = await api.libraryPage({ shelf: 'in_progress' });
  assert.equal(under.rows[0].id, 'a2', 'the last taken up first');
});

test('a tag goes on an item and comes off, in the library, the search and the user\'s tags', async () => {
  const { api } = await visit();
  const item = (await api.libraryPage({ limit: 100 })).rows.find((r) => r.id === 'b4');
  const tagged = async () => [
    (await api.libraryPage({ limit: 100 })).rows.find((r) => r.id === 'b4').fields.tag || [],
    (await api.search('time machine')).results.find((r) => r.id === 'b4').fields.tag || [],
    (await api.userTags()).tags,
  ];
  const [before, , all] = await tagged();
  await api.tagItem('for the train', item);
  assert.deepEqual(await tagged(), [[...before, 'for the train'], [...before, 'for the train'], [...all, 'for the train'].sort()]);
  await api.tagItem('for the train', item, false);
  assert.deepEqual(await tagged(), [before, before, all]);
  await assert.rejects(api.tagItem('x', { media_type: 'game', external_ids: {} }), /without external ids/);
});

test('a request is asked for, decided and withdrawn, and Home counts it', async () => {
  const { api } = await visit();
  const keys = async (path) => (await requests(api, 'GET', path)).requests.map((r) => r.key);
  const open = async () => Number((await api.fill('palantarr-requests', 'open')).value);
  const [mine, all, count] = [await keys('mine'), await keys('all'), await open()];
  const body = { plugin: 'demo-books', media_type: 'book', item_id: 'b6', title: 'Moby-Dick', image: null };
  const asked = await requests(api, 'POST', 'requests', body);
  assert.equal(asked.status, 'requested', 'an approver\'s own goes straight through');
  assert.deepEqual([await keys('mine'), await keys('all'), await open()], [[asked.key, ...mine], [asked.key, ...all], count + 1]);
  assert.equal((await api.fill('palantarr-requests', 'latest')).items[0].title, 'Moby-Dick');
  assert.equal((await requests(api, 'POST', 'requests', body)).key, asked.key, 'asked twice, it stands');
  assert.equal((await keys('mine')).length, mine.length + 1);
  await requests(api, 'POST', 'withdraw', { key: asked.key });
  assert.deepEqual([await keys('mine'), await keys('all')], [mine, all]);

  const waiting = 'user@example.com|demo-books|b5';
  assert.equal((await api.fill('palantarr-requests', 'waiting')).value, '1');
  await requests(api, 'POST', 'decline', { key: waiting, reason: 'Have it' });
  assert.deepEqual(await api.fill('palantarr-requests', 'waiting').then((f) => [f.value, f.tone]), ['0', undefined]);
  const there = (await requests(api, 'GET', 'mine')).requests.find((r) => r.key === waiting);
  assert.deepEqual([there.status, there.message], ['declined', 'Have it']);
  await assert.rejects(requests(api, 'POST', 'approve', { key: waiting }), /already/);
});

test('a title is followed and unfollowed, and a tag with what it finds', async () => {
  const { api } = await visit();
  const follows = () => requests(api, 'GET', 'follows');
  const title = { plugin: 'demo-books', media_type: 'book', item_id: 'b7', title: 'Persuasion' };
  await requests(api, 'POST', 'follow', title);
  assert.deepEqual((await follows()).follows.map((f) => f.title), ['Persuasion']);
  await requests(api, 'POST', 'unfollow', { plugin: 'demo-books', item_id: 'b7' });
  assert.deepEqual((await follows()).follows, []);

  const had = (await follows()).tags.length;
  const followed = await requests(api, 'POST', 'tags/follow', { prefix: 'author', value: 'Herman Melville', mode: 'request' });
  assert.deepEqual(followed.titles.map((t) => [t.id, t.requested]), [['b6', true]]);
  assert.equal((await requests(api, 'POST', 'tags/follow', { prefix: 'author', value: 'Herman Melville', mode: 'show' })).mode, 'show');
  assert.equal((await follows()).tags.length, had + 1, 'the same follow, changed');
  await requests(api, 'POST', 'tags/unfollow', { key: followed.key });
  assert.equal((await follows()).tags.length, had);
});

test('a note, a play and a problem are kept for the visit', async () => {
  const { api } = await visit();
  await api.pluginApp('demo-books', 'POST', 'notes/demo-books:b9', null, { text: 'Next' });
  assert.equal((await api.pluginApp('demo-books', 'GET', 'notes')).notes['demo-books:b9'], 'Next');
  await api.pluginApp('demo-games', 'POST', 'play-log', null, { game_id: 'ucity', minutes: 20, note: 'Trams' });
  const [entry] = (await api.pluginApp('demo-games', 'GET', 'play-log')).entries;
  assert.deepEqual([entry.title, entry.minutes, entry.note], ['µCity', 20, 'Trams']);
  const problem = await requests(api, 'POST', 'problems', { ...book, item_id: 'b4', title: 'The Time Machine', kind: 'issue', message: 'Torn' });
  await requests(api, 'POST', 'problems/resolve', { key: problem.key, status: 'dismissed' });
  assert.deepEqual((await requests(api, 'GET', 'problems')).problems.map((p) => [p.message, p.status]), [['Torn', 'dismissed']]);
});

test('an emulator\'s saves, states and settings are kept for the visit', async () => {
  const { api } = await visit();
  const call = (method, path, query, body) => api.pluginApp('emulatorjs-integration', method, path, query, body);
  assert.equal((await call('GET', 'core/cores/reports/gambatte.json')).held, true);
  assert.deepEqual(await call('GET', 'sram/city'), { found: false, version: 0, data: null });
  assert.deepEqual(await call('POST', 'sram/city', null, { data: 'AAAA', title: 'µCity', version: 0 }), { saved: true, bytes: 3, version: 1 });
  assert.equal((await call('GET', 'sram/city')).data, 'AAAA');
  assert.deepEqual((await call('GET', 'sram')).items.map((i) => [i.key, i.title, i.bytes, i.version]), [['city', 'µCity', 3, 1]]);
  const sha = 'a'.repeat(64);
  assert.deepEqual(await call('GET', `parts/${sha}`, { size: 5 }), { held: false, got: 0 });
  assert.deepEqual(await call('POST', `parts/${sha}`, null, { size: 5, at: 0, data: btoa('abc') }), { held: false, got: 3 });
  assert.deepEqual(await call('POST', `parts/${sha}`, null, { size: 5, at: 3, data: btoa('de') }), { held: true, got: 5 });
  assert.equal(atob((await call('GET', `parts/${sha}`, { from: 1 })).data), 'bcde');
  await call('POST', 'saves/city:1', null, { file: { sha256: sha, size: 5 }, title: 'µCity', version: 0 });
  assert.deepEqual((await call('GET', 'saves/city:1')).file, { sha256: sha, size: 5 });
  await call('POST', 'sram/city/delete');
  assert.deepEqual((await call('GET', 'sram')).items, []);
});

test('an item with a built file opens it, with its credit; the rest don\'t', async () => {
  const { api, apiOrigin } = await visit();
  const rows = (await api.libraryPage({ limit: 100 })).rows;
  const row = rows.find((r) => r.id === 'b4');
  assert.deepEqual(row.asset_types, ['application/epub+zip']);
  assert.match(row.overview, /Opens here: a test edition\.$/);
  assert.equal(rows.find((r) => r.id === 'b9').asset_types, undefined);
  const found = (await api.search('time machine')).results.find((r) => r.id === 'b4');
  assert.deepEqual([found.asset_types, found.overview], [row.asset_types, row.overview]);

  const { assets: [asset] } = await api.itemAssets(...place);
  assert.deepEqual([asset.id, asset.filename, asset.file], ['time.epub', 'time.epub', undefined]);
  const { url } = await api.assetGrant(...place, asset.id);
  assert.equal(url, `${FILES}media/demo-books/b4/time.epub`);
  assert.equal(apiOrigin(), 'https://pages.example', 'its files are the page\'s own, whatever server was chosen before');
  await assert.rejects(api.itemAssets('demo-books', 'book', 'b9'), /it needs a server/);
  await assert.rejects(api.assetGrant(...place, 'other.epub'), /it needs a server/);
});

test('an item with a recording of a session is opened as one, whichever viewer starts it; the rest are refused', async () => {
  const { api } = await visit();
  const row = (await api.libraryPage({ limit: 100 })).rows.find((r) => r.id === 'f4');
  assert.deepEqual(row.asset_types, ['application/x-example-disc']);
  assert.deepEqual(await api.itemAssets('demo-films-music', 'movie', 'f4'), { assets: [] });
  const item = { plugin: 'demo-films-music', media_type: 'movie', item_id: 'f4' };
  for (const viewer of ['deck', 'other']) {
    assert.deepEqual(await api.startSession(viewer, 'play', item, {}), {
      state: 'recorded', url: `${FILES}media/demo-films-music/f4/a%20disc.webm`, needs: 'A server of your own.',
    });
  }
  assert.equal((await api.startSession('deck', 'play', { ...item, item_id: 'f1' }, {})).state, 'full');
});

test('a screen\'s built file is read from what was built, its others from the plugin\'s copies', async () => {
  const { api } = await visit();
  const { bytes } = await api.pluginUiBytes('emulatorjs-integration', 'data/emulator.min.js');
  assert.equal(new TextDecoder().decode(bytes), 'media/ui/emulatorjs-integration/data/emulator.min.js');
  asked.length = 0;
  await api.pluginUi('demo-books', 'shelf.js');
  assert.ok(asked.includes(`${FILES}ui/demo-books/shelf.js`));
});

test('without built media nothing opens, said in the console', async (t) => {
  const warned = t.mock.method(console, 'warn', () => {});
  built = false;
  try {
    const { api } = await visit();
    assert.equal((await api.libraryPage({ limit: 100 })).rows.find((r) => r.id === 'b4').asset_types, undefined);
    assert.match(warned.mock.calls[0].arguments[0], /nothing opens/);
  } finally { built = true; }
});

test('what needs a server says so, and changes nothing', async () => {
  const { api } = await visit();
  const needs = /not in the demo: it needs a server/;
  await assert.rejects(api.saveBranding({ app_name: 'X' }), needs);
  await assert.rejects(api.runJob('a', 'b'), needs);
  await assert.rejects(requests(api, 'POST', 'removals', { title: 'X' }), needs);
  await assert.rejects(api.pluginApp('reports', 'POST', 'run', null, { spec: {} }), needs);
  await assert.rejects(api.exportSettings(), needs);
  assert.equal((await api.startSession('demo-sessions', 'screen', {}, {})).state, 'full');
  assert.ok((await api.syncNow()).pending !== undefined);
  assert.equal(await api.logClientError({ message: 'x' }), null);
});
