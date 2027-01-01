// The element helper the app and every plugin screen use: run with
// `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

// Just enough of a document for el(): attributes, properties, listeners, children.
class FakeNode {
  constructor(tag) {
    Object.assign(this, { tag, attributes: {}, listeners: {}, children: [], className: '', textContent: '', disabled: false });
  }
  setAttribute(k, v) { this.attributes[k] = String(v); }
  addEventListener(k, f) { this.listeners[k] = f; }
  append(...c) { this.children.push(...c); }
  get value() { return this.v; }
  // How many children there were when it was set.
  set value(v) { this.v = v; this.valueAfter = this.children.length; }
}
globalThis.document = { createElement: (tag) => new FakeNode(tag) };
globalThis.location = new URL('https://palantarr.example/library');
const { el, fieldText, imageSrc, itemRow, picture, pluginImagePath, typeColour, localDay, permissionLabel, installLabel, HOST_HELPERS } = await import('../lib/el.js');

test('attributes, text and children', () => {
  const n = el('a', { class: 'btn', href: '#x', text: 'Go', 'data-id': 3 }, ['!', null, false, el('b')]);
  assert.equal(n.className, 'btn');
  assert.deepEqual(n.attributes, { href: '#x', 'data-id': '3' });
  assert.equal(n.textContent, 'Go');
  assert.equal(n.children.length, 2, 'null and false are no child');
  assert.equal(n.children[0], '!');
});

test('a handler is listened for, whatever its case', () => {
  const f = () => {};
  assert.equal(el('input', { onInput: f }).listeners.input, f);
  assert.equal(el('input', { oninput: f }).listeners.input, f);
});

/** A press, and what it stopped. */
const press = () => ({ stopped: [], preventDefault() { this.stopped.push('default'); }, stopPropagation() { this.stopped.push('bubbling'); } });

for (const on of ['onclick', 'onsubmit']) {
  test(`${on}: a press does its work once: another waits for the first's to end, however it does`, async () => {
    const ends = [];
    const { listeners } = el('button', { [on]: () => new Promise((resolve, reject) => { ends.push({ resolve, reject }); }) });
    const go = listeners[on.slice(2)];
    const first = go(press());
    const again = press();
    go(again);
    assert.equal(ends.length, 1);
    assert.deepEqual(again.stopped, ['default', 'bubbling'], "nor is it the form's, or the row's behind it");
    ends[0].resolve();
    await first;
    const second = go(press());
    assert.equal(ends.length, 2);
    ends[1].reject(new Error('refused'));
    await assert.rejects(second, /refused/, 'a failure nobody handled is still reported');
    go(press());
    assert.equal(ends.length, 3);
  });
}

test('a press whose work is done at once is never held, nor is typing', () => {
  let n = 0;
  const { listeners } = el('button', { onclick: () => { n += 1; }, oninput: () => { n += 10; return new Promise(() => {}); } });
  for (const _ of [1, 2]) { listeners.click(press()); listeners.input(press()); }
  assert.equal(n, 22);
});

test('a boolean sets its property, or its attribute when it has none', () => {
  assert.equal(el('button', { disabled: true }).disabled, true);
  assert.equal(el('button', { disabled: false }).disabled, false);
  const b = el('button', { 'aria-pressed': true, hidden: null });
  assert.deepEqual(b.attributes, { 'aria-pressed': '' });
  assert.deepEqual(el('button', { 'aria-pressed': false }).attributes, {});
});

test('a value is set once the children are in, so a select picks its option', () => {
  const s = el('select', { value: 'b' }, [el('option'), el('option')]);
  assert.deepEqual([s.value, s.valueAfter, s.attributes], ['b', 2, {}]);
});

test('a field reads by its kind: a list joined, a rating to one place, bytes sized', () => {
  assert.equal(fieldText({ kind: 'bytes' }, 1536), '2 KiB');
  assert.equal(fieldText({ kind: 'tags' }, ['Drama', 'Crime']), 'Drama, Crime');
  assert.equal(fieldText({ kind: 'rating' }, 7.24), '7.2');
  assert.equal(fieldText({ kind: 'number' }, 7.25), '7.25');
  assert.equal(fieldText(null, 0), '0');
  assert.deepEqual([fieldText({}, null), fieldText({}, '')], ['', '']);
});

test('an item row opens its item by its title, a button, and carries its picture, meta and action', () => {
  let opened = null;
  const action = el('button');
  const item = { title: 'Orbit Line', subtitle: '2001', in_library: true };
  const row = itemRow(item, { icon: 'film.svg', meta: 'Films', open: (i) => { opened = i; }, action });
  assert.equal(row.children[0].className, 'type-icon', 'no picture: its type icon');
  assert.deepEqual(row.children.slice(1, 3).map((c) => c.textContent), ['Orbit Line', '2001']);
  const meta = row.children[3];
  assert.deepEqual([meta.children[0].textContent, meta.children[1].textContent, meta.children[2]], ['Films', 'In library', action]);
  const title = row.children[1];
  assert.deepEqual([title.tag, title.attributes.type, title.className], ['button', 'button', 'row-title row-open']);
  assert.equal(row.listeners.click, undefined, 'the row itself is no control');
  title.listeners.click();
  assert.equal(opened, item);
  const bare = itemRow({ title: 'x', image: '/api/v1/plugins/shelf/images/x.jpg' }, { meta: '', open: () => {} });
  assert.equal(bare.children[0].className, 'row-thumb');
  assert.equal(bare.children[2].children.length, 1, 'no tag, no action');
  const away = itemRow({ title: 'x', image: '/oauth2/sign_out' }, { icon: 'film.svg', meta: '', open: () => {} });
  assert.equal(away.children[0].className, 'type-icon', "an image the page mustn't load: its type icon");
});

test("a cover is shown whole in its place by its picture's own shape, but for one all but the place's", () => {
  /** What `picture` sets of its size, once a picture that wide and high is in it. */
  const loaded = (wide, high, cover = true) => {
    const img = Object.assign(picture('/api/v1/plugins/shelf/images/x.jpg', { of: 'x', cover }), { naturalWidth: wide, naturalHeight: high, style: {} });
    img.listeners.load({ target: img });
    return img.style;
  };
  const square = loaded(300, 300);
  assert.deepEqual([square.aspectRatio, square.height, square.width], ['1', 'auto', undefined], 'as wide as its place');
  assert.match(square.marginTop, /\* 0\.5 \*/, "what the place has besides is above it");
  const wide = loaded(1600, 800);
  assert.match(wide.marginTop, /\* 1 \*/);
  const tall = loaded(300, 900);
  assert.match(tall.width, /\* 0\.5\)/, 'as high as its place');
  assert.match(tall.marginInline, /\* 0\.25\)/);
  assert.equal(tall.marginTop, undefined);
  for (const [w, h] of [[200, 300], [700, 1000], [620, 1000]]) assert.deepEqual(loaded(w, h), {}, `${w}x${h} fills it`);
  assert.deepEqual(loaded(0, 0), {}, 'a picture that says no size');
  assert.deepEqual(loaded(300, 300, 1), {}, 'a square place');
  assert.match(loaded(200, 300, 1).width, /\* 0\.666/, 'a book in a square place');
  assert.equal(picture('/api/v1/plugins/shelf/images/x.jpg', { of: 'x' }).listeners.load, undefined, 'any other picture is as its style has it');
});

test("a picture that isn't there, or doesn't load, gives way to what's shown instead, and one that failed is logged", (t) => {
  const logged = t.mock.method(console, 'error', () => {});
  const src = '/api/v1/plugins/shelf/images/x.jpg';
  const blank = el('i');
  const failing = (img) => {
    const put = [];
    img.listeners.error({ target: { replaceWith: (...nodes) => put.push(...nodes) } });
    return put;
  };
  const img = picture(src, { of: 'x', class: 'cover', instead: () => blank });
  assert.deepEqual([img.tag, img.className, img.attributes], ['img', 'cover', { alt: '', loading: 'lazy', src }]);
  assert.deepEqual(failing(img), [blank]);
  assert.deepEqual(logged.mock.calls[0].arguments, ['no picture for x', src]);
  assert.deepEqual(failing(picture(src, { of: 'x' })), [], 'nothing instead: gone');
  for (const none of [null, '', '/oauth2/sign_out', 'assets/../me']) {
    assert.equal(picture(none, { of: 'x', instead: () => blank }), blank, String(none));
    assert.equal(picture(none, { of: 'x' }), null);
  }
  assert.equal(picture('assets/shots/a.png', { of: 'x' }).attributes.src, 'assets/shots/a.png', "the app's own");
  assert.equal(logged.mock.callCount(), 2, 'none given is no failure');
  const row = (options) => itemRow({ title: 'x', image: src }, { meta: '', open: () => {}, ...options }).children[0];
  const [icon] = failing(row({ icon: 'film.svg' }));
  assert.deepEqual([icon.className, icon.attributes.src], ['type-icon', 'film.svg'], "a row's: its type's icon");
});

test("a framed screen's image is fetched for it only from a plugin's image proxy", () => {
  for (const ok of ['/api/v1/plugins/shelf/images/item/abc_1', '/api/v1/plugins/shelf/images/cover/a%20b?size=thumb']) {
    assert.equal(pluginImagePath(ok), ok);
  }
  for (const bad of ['/api/v1/me', '/api/v1/plugins/shelf/app/notes', '/api/v1/plugins/shelf/images/',
    '/api/v1/plugins/shelf/images/../../../me', '/api/v1/plugins/shelf/images/a/%2e%2e/b', '/api/v1/plugins/../images/a',
    'https://elsewhere.example/api/v1/plugins/shelf/images/a', '//elsewhere.example/api/v1/plugins/shelf/images/a',
    'data:image/png;base64,AA', '/api/v1/plugins/shelf/images/%E0%A4%A', '', null]) {
    assert.equal(pluginImagePath(bad), null, String(bad));
  }
});

// A plugin's image URL is loaded with the login on the app's origin: only
// its image proxy there, never another of the app's routes (`/oauth2/sign_out`).
test("a plugin's image loads from its image proxy, inline, or another site: nothing else of the app's", () => {
  for (const ok of ['/api/v1/plugins/shelf/images/cover/1.jpg?size=thumb', 'https://palantarr.example/api/v1/plugins/shelf/images/a',
    'https://art.example/a.jpg', 'http://art.example:8080/a.jpg', 'data:image/png;base64,AA']) {
    assert.equal(imageSrc(ok), ok, ok);
  }
  for (const bad of ['/oauth2/sign_out', 'oauth2/sign_out', '../oauth2/sign_out', './x.jpg', 'x.jpg', '?logout=1',
    'https://palantarr.example/oauth2/sign_out', '//palantarr.example/oauth2/sign_out', '//art.example/a.jpg',
    '\\\\art.example/a.jpg', '/\\art.example/a.jpg', 'https:/\\art.example/a.jpg', 'https:art.example/a.jpg',
    '/api/v1/plugins/shelf/images/../../../me', 'javascript:alert(1)', 'data:text/html,x', 'blob:https://x/1', '', null, 42]) {
    assert.equal(imageSrc(bad), null, String(bad));
  }
});

test("a media type's colour is the same hue for the same id, and one lightness", () => {
  assert.equal(typeColour('book'), typeColour('book'));
  assert.notEqual(typeColour('book'), typeColour('film'));
  assert.match(typeColour('book'), /^hsl\(\d+ 55% 58%\)$/);
});

test("a day is the local calendar's, as YYYY-MM-DD", () => {
  assert.equal(localDay(new Date(2026, 0, 31, 23, 30)), '2026-01-31');
  assert.equal(localDay(new Date(2026, 1, 1, 0, 5)), '2026-02-01');
});

test('a permission reads in words', () => {
  assert.equal(permissionLabel('acts-with.manage_library'), 'Act for you: manage library');
  assert.equal(permissionLabel('hears.*'), 'Hear events: every event');
  assert.equal(permissionLabel('hears.media.available'), 'Hear events: media.available');
  assert.equal(permissionLabel('runs.fetcher'), 'Use its own program: fetcher');
  assert.equal(permissionLabel('fetches.cores'), 'Have files fetched: cores');
  assert.equal(permissionLabel('search'), "Use other plugins': search");
});

test('an install kind reads in words, each the server has', () => {
  assert.deepEqual(['wasm', 'helm', 'compose', 'kubernetes'].map(installLabel), ['In-process (wasm)', 'Helm', 'Docker Compose', 'Kubernetes']);
  assert.equal(installLabel(undefined), 'Own service');
});

test('the helpers a screen gets, in the app and in a frame alike', () => {
  for (const f of [el, fieldText, itemRow, typeColour, localDay, permissionLabel, installLabel]) {
    assert.ok(Object.values(HOST_HELPERS).includes(f), f.name);
  }
  assert.equal(typeof HOST_HELPERS.svgEl, 'function');
});
