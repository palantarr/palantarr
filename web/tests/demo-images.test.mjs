// The static demo's covers: a plugin's image is the demo's copy under
// assets/demo/images/ (written by .github/scripts/demo-files.mjs), in the
// shell and through the host for a framed screen; and the demo's items share
// their tags across media types. Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

globalThis.location = new URL('https://palantarr.example/app.html?demo=1');
globalThis.window = { location: globalThis.location, addEventListener() {}, dispatchEvent() {} };
globalThis.localStorage = { getItem: () => null, setItem() {}, removeItem() {} };
globalThis.sessionStorage = { getItem: () => null, setItem() {}, removeItem() {} };
const { isDemo, pluginImage } = await import('../lib/api.js');
const { imageSrc, HOST_HELPERS } = await import('../lib/dom.js');
const { libraryPage } = await import('../lib/library-page.js');

const demoFile = (name) => new URL(`../assets/demo/${name}`, import.meta.url);
const library = JSON.parse(readFileSync(demoFile('library.json'), 'utf8'));
const COVER = '/api/v1/plugins/demo-books/images/cover/book/b2.jpg';

test("in the demo, a plugin's image is the demo's copy of it", () => {
  assert.ok(isDemo());
  assert.equal(imageSrc(`${COVER}?size=thumb`), demoFile('images/demo-books/cover/book/b2.jpg').href);
  assert.equal(imageSrc('https://art.example/a.jpg'), 'https://art.example/a.jpg', 'another site as it is');
  assert.equal(imageSrc('/oauth2/sign_out'), null, 'nothing else of the app');
});

test("an <img> a screen makes of a plugin's image loads the demo's copy, beside the app, never the site's root", () => {
  const made = [];
  globalThis.document = { createElement: (tag) => { const n = { tag, attributes: {}, setAttribute(k, v) { this.attributes[k] = String(v); }, append() {} }; made.push(n); return n; } };
  const { el } = HOST_HELPERS;
  const src = el('img', { class: 'cover-art', src: `${COVER}?size=thumb`, alt: '' }).attributes.src;
  // Relative to the app's own files, so it holds under Pages' /<repo>/ too.
  assert.equal(src, demoFile('images/demo-books/cover/book/b2.jpg').href);
  assert.equal(el('img', { src: 'https://art.example/a.jpg' }).attributes.src, 'https://art.example/a.jpg', 'another site as it is');
  assert.equal(el('a', { href: COVER }).attributes.href, COVER, "only an image's source");
});

test("a framed screen's image, through the host, is fetched from the demo's copy", async () => {
  const asked = [];
  globalThis.fetch = async (url) => {
    asked.push(String(url));
    return new Response(new Blob(['x'], { type: 'image/jpeg' }), { status: 200 });
  };
  assert.equal((await pluginImage(COVER)).type, 'image/jpeg');
  assert.deepEqual(asked, [demoFile('images/demo-books/cover/book/b2.jpg').href]);
});

test("every demo item's image is a file the demo has", () => {
  const shown = library.items.filter((i) => i.image);
  assert.ok(shown.length >= 10, `the covered items (${shown.length})`);
  for (const i of shown) {
    assert.ok(existsSync(fileURLToPath(imageSrc(i.image))), `${i.title}: ${i.image}`);
  }
});

test('a tag finds a work in every media type the demo has it in', () => {
  const types = (q) => new Set(libraryPage(library, { q, limit: '500' }).rows.map((r) => r.media_type));
  const shelley = types('author:"Mary Shelley"');
  assert.ok(shelley.size >= 3, [...shelley].join(', '));
  assert.deepEqual([...shelley].sort(), ['audiobook', 'book', 'comic', 'movie']);
  for (const q of ['author:"Bram Stoker"', 'author:"Arthur Conan Doyle"']) {
    assert.deepEqual([...types(q)].sort(), ['audiobook', 'book', 'movie'], q);
  }
  assert.deepEqual([...types('genre:horror')].sort(), ['audiobook', 'book', 'comic', 'movie', 'music']);
  assert.deepEqual([...types('collection:Frankenstein')].sort(), ['audiobook', 'book', 'comic', 'movie']);
});
