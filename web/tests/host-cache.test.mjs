// A screen's mediaTypes() and pluginNames() answer from what the shell
// already read, not with a request of their own per screen. Run with
// `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

globalThis.location = new URL('http://palantarr.localhost/');
globalThis.window = { location: globalThis.location, addEventListener() {}, dispatchEvent() {} };
globalThis.localStorage = { getItem: () => null, setItem() {}, removeItem() {} };
globalThis.sessionStorage = { getItem: () => null, setItem() {}, removeItem() {} };
const { createHost } = await import('../lib/host.js');

const TYPES = [{ id: 'film', label: 'Films', image: '/api/v1/plugins/films/images/i.png' }, { id: 'book', label: 'Books' }];
const PLUGINS = [{ id: 'films', name: 'Films' }, { id: 'shelf', name: 'Shelf' }];

/** Counts the requests made, answering `answer`. */
function counting(answer) {
  const asked = [];
  globalThis.fetch = async (url) => {
    asked.push(String(url));
    return new Response(JSON.stringify(answer), { status: 200, headers: { 'content-type': 'application/json' } });
  };
  return asked;
}

test("the shell's media types and plugins answer a screen without a request", async () => {
  const asked = counting([]);
  const host = createHost({ plugin: 'shelf', mediaType: 'film', known: { mediaTypes: () => TYPES, plugins: () => PLUGINS } });
  assert.deepEqual(await host.mediaTypes(), [TYPES[0]]);
  assert.deepEqual(await host.pluginNames(), { films: 'Films', shelf: 'Shelf' });
  assert.deepEqual(asked, []);
  // An image a media type names is the screen's to show, as when read.
  globalThis.fetch = async () => new Response(new Blob(['x'], { type: 'image/png' }), { status: 200 });
  assert.equal((await host.image(TYPES[0].image)).type, 'image/png');
});

test('with nothing read yet, the host asks the server', async () => {
  const asked = counting(TYPES);
  const host = createHost({ plugin: 'shelf', known: { mediaTypes: () => [], plugins: () => [] } });
  assert.deepEqual(await host.mediaTypes(), TYPES);
  assert.equal(asked.length, 1);
});
