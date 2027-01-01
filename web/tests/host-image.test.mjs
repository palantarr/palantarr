// A screen's images through the host (`image(path)`): its own plugin's,
// and those the host has given it (an item's cover from the merged views,
// its context), never another plugin's that the screen named itself (by
// its path, its route's params or its own backend's answers). Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

globalThis.location = new URL('http://palantarr.localhost/');
globalThis.window = { location: globalThis.location, addEventListener() {}, dispatchEvent() {} };
globalThis.localStorage = { getItem: () => null, setItem() {}, removeItem() {} };
globalThis.sessionStorage = { getItem: () => null, setItem() {}, removeItem() {} };
const { createHost } = await import('../lib/host.js');

const FILMS = '/api/v1/plugins/films/images/cover/1.jpg';

/** A server answering every image, and `answer` for the rest. */
function serving(answer) {
  globalThis.fetch = async (url) => {
    const u = new URL(String(url), 'http://palantarr.localhost');
    if (u.pathname.includes('/images/')) return new Response(new Blob(['x'], { type: 'image/jpeg' }), { status: 200 });
    return new Response(JSON.stringify(answer(u)), { status: 200, headers: { 'content-type': 'application/json' } });
  };
}

test("a screen gets its own plugin's images", async () => {
  serving(() => ({}));
  const host = createHost({ plugin: 'shelf' });
  assert.equal((await host.image('/api/v1/plugins/shelf/images/a%20b.jpg')).type, 'image/jpeg');
});

test("another plugin's image it was never given is refused", async () => {
  serving(() => ({}));
  const host = createHost({ plugin: 'shelf' });
  await assert.rejects(host.image(FILMS), /not an image this screen was given/);
  await assert.rejects(host.image('/api/v1/plugins/shelf/../films/images/x.jpg'));
});

test('an image the merged views gave it is its to show', async () => {
  serving(() => ({ rows: [{ title: 'Dune', plugin: 'films', image: FILMS }], total: 1, failures: [] }));
  const host = createHost({ plugin: 'shelf' });
  await assert.rejects(host.image(FILMS));
  await host.libraryPage({});
  assert.equal((await host.image(FILMS)).type, 'image/jpeg');
});

test('an image in its context, as the shell gave it, is its to show', async () => {
  serving(() => ({}));
  const host = createHost({ plugin: 'shelf', context: { plugin: 'films', image: FILMS } });
  assert.equal((await host.image(FILMS)).type, 'image/jpeg');
});

test("an image only its own backend's answer named is refused: the plugin chose it", async () => {
  const TV = 'http://palantarr.localhost/api/v1/plugins/tv/images/p.png';
  serving(() => ({ requests: [{ image: TV }] }));
  const host = createHost({ plugin: 'shelf' });
  await host.call('GET', 'mine');
  await assert.rejects(host.image(TV), /not an image this screen was given/);
});

test('an image only its route params named is refused: the screen can set them', async () => {
  serving(() => ({}));
  const host = createHost({ plugin: 'shelf', params: { open: FILMS } });
  await assert.rejects(host.image(FILMS), /not an image this screen was given/);
});
