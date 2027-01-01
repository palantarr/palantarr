// A screen for one media type is held to it: every merged call its host
// makes asks for that type, whatever the screen passes. Run with
// `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

// The browser's globals the app reads, as a page on its own origin has them.
globalThis.location = new URL('http://palantarr.localhost/');
globalThis.window = { location: globalThis.location, addEventListener() {}, dispatchEvent() {} };
globalThis.localStorage = { getItem: () => null, setItem() {}, removeItem() {} };
globalThis.sessionStorage = { getItem: () => null, setItem() {}, removeItem() {} };
const { createHost } = await import('../lib/host.js');

/** What the host asked the server for, by URL, answering every call. */
function recording() {
  const asked = [];
  globalThis.fetch = async (url) => {
    asked.push(new URL(String(url), 'http://app.invalid'));
    const body = String(url).includes('/media-types') ? [{ id: 'book' }, { id: 'movie' }] : { items: [], entries: [], results: [], failures: [] };
    return new Response(JSON.stringify(body), { status: 200, headers: { 'content-type': 'application/json' } });
  };
  return asked;
}

test("a type's screen can't ask the merged views about another type", async () => {
  const asked = recording();
  const host = createHost({ plugin: 'shelf', mediaType: 'book' });
  assert.equal(host.mediaType, 'book');
  await host.calendar('2026-12-01', '2026-12-31');
  await host.calendar('2026-12-01', '2026-12-31', 'movie');
  await host.libraryPage({ media_types: 'movie,book' });
  await host.libraryPage({ key: 'films:movie:1' });
  await host.search('dune', 'movie');
  const types = await host.mediaTypes();
  assert.deepEqual(types.map((t) => t.id), ['book']);
  const scope = asked.filter((u) => !u.pathname.endsWith('/media-types'))
    .map((u) => u.searchParams.get('media_types'));
  assert.deepEqual(scope, ['book', 'book', 'book', 'book', 'book']);
});

test('a screen for no type asks for what it names', async () => {
  const asked = recording();
  const host = createHost({ plugin: 'shelf' });
  assert.equal(host.mediaType, null);
  await host.calendar('2026-12-01', '2026-12-31');
  await host.libraryPage({ media_types: 'movie' });
  assert.deepEqual(asked.map((u) => u.searchParams.get('media_types')), [null, 'movie']);
});

test('a screen is told what of its own plugin is not on the server followed yet', async () => {
  const { HOST_CALLS } = await import('../lib/host.js');
  assert.ok(HOST_CALLS.includes('following'));
  let status = { following: 'http://palantarr.example', pending: 5, pending_by_plugin: { shelf: 2, notes: 3 }, last_synced: '2026-12-28T10:00:00Z', error: null, sign_in: false };
  globalThis.fetch = async () => new Response(JSON.stringify(status), { status: 200, headers: { 'content-type': 'application/json' } });
  const following = () => createHost({ plugin: 'shelf' }).following();
  assert.deepEqual(await following(), { server: 'http://palantarr.example', pending: 2, uncounted: false, last_synced: '2026-12-28T10:00:00Z', error: null });
  status = { ...status, pending_by_plugin: undefined, sign_in: true, uncounted: true };
  assert.deepEqual((({ pending, uncounted, error }) => [pending, uncounted, error])(await following()), [0, true, 'you need to sign in there again']);
  status = { following: null, pending: 0 };
  assert.equal(await following(), null);
});

test('a screen may have this device look at the server followed now', async () => {
  const asked = [];
  globalThis.fetch = async (url, init = {}) => {
    asked.push(`${init.method || 'GET'} ${new URL(url, 'http://x').pathname}${new URL(url, 'http://x').search}`);
    return new Response(JSON.stringify({ following: 'http://palantarr.example', pending: 0 }), { status: 200, headers: { 'content-type': 'application/json' } });
  };
  const { server } = await createHost({ plugin: 'shelf' }).following({ look: true });
  assert.equal(server, 'http://palantarr.example');
  assert.deepEqual(asked, ['POST /api/v1/sync/now?look=true']);
});

test('the library is read a page at a time: there is no whole-library call', async () => {
  const { HOST_CALLS } = await import('../lib/host.js');
  const host = createHost({ plugin: 'shelf' });
  assert.ok(!HOST_CALLS.includes('library'));
  assert.equal(host.library, undefined);
});

test("a screen asks the app to apply the shell's styles again through the host, framed or not", async () => {
  const { HOST_CALLS } = await import('../lib/host.js');
  assert.ok(HOST_CALLS.includes('refreshStyles'));
  let asked = 0;
  const host = createHost({ plugin: 'restyle', refreshStyles: () => { asked += 1; } });
  await host.refreshStyles();
  assert.equal(asked, 1);
});

test("a screen's shelves are its media type's, and only an item is opened", async () => {
  const seen = [];
  const host = createHost({
    plugin: 'shelf',
    mediaType: 'book',
    shelves: { read: async (type) => { seen.push(['read', type]); return []; }, write: async (type, list) => { seen.push(['write', type, list]); } },
    openItem: async (i) => { seen.push(['open', i.id]); },
  });
  await host.shelves();
  await host.saveShelves([{ id: 'a' }]);
  await assert.rejects(host.saveShelves('a'), /takes a list/);
  await host.openItem({ plugin: 'shelf', media_type: 'book', id: '1', title: 'One' });
  await host.openItem({ id: '1' });
  assert.deepEqual(seen, [['read', 'book'], ['write', 'book', [{ id: 'a' }]], ['open', '1']]);
});
