// The library screen against a fake host and a minimal DOM: what it asks
// for, and what it says when a read fails. Run with
// `node --test plugins/library/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { pictureBy, queryTerms, termText, typedTerms } from '../../../web/lib/el.js';

/** `nodes` as children: nested lists flattened, nothing left out. */
const kept = (nodes) => nodes.flat(Infinity).filter((n) => n !== null && n !== undefined && n !== '');

/** An element as far as the screen uses one: attributes, children, text. */
class FakeElement {
  constructor(tag = 'palantarr-library', attrs = {}, children = []) {
    this.tag = tag;
    this.attrs = attrs;
    this.dataset = {};
    this.ownerDocument = { activeElement: null };
    this.children = kept([children]);
  }

  // The screen has an append() of its own: the fake's never calls it.
  append(...nodes) { this.children.push(...kept(nodes)); }

  replaceChildren(...nodes) { this.children = kept(nodes); }

  replaceWith() {}

  addEventListener() {}

  setAttribute(name, value) { this.attrs[name] = value; }

  focus() {}

  querySelectorAll() { return []; }

  set textContent(value) { this.attrs.text = value; this.children = []; }

  get textContent() {
    return (this.attrs.text || '') + this.children.map((c) => (typeof c === 'string' ? c : c.textContent)).join('');
  }

  /** Every element under this one, this one first. */
  all() { return [this, ...this.children.filter((c) => typeof c !== 'string').flatMap((c) => c.all())]; }
}

let View;
globalThis.HTMLElement = FakeElement;
globalThis.customElements = { define: (_, cls) => { View = cls; } };
await import('../ui/library.js');

/** The most items a shelf's row asks for. */
const ROW = 24;

const BOOKS = { id: 'book', name: 'Books', icon: 'data:image/svg+xml,books', services: ['library', 'calendar'], plugins: ['shelf'] };

/** A host answering as `over` says, else with one media type, one plugin
 *  and an empty library; what it was asked kept in `asked`. */
function fakeHost(over = {}) {
  const asked = [];
  const host = {
    params: {},
    injectStyle: () => {},
    module: (path) => import(`../ui/${path}`),
    el: (tag, attrs, children) => new FakeElement(tag, attrs || {}, children || []),
    picture: pictureBy((tag, attrs) => new FakeElement(tag, attrs)),
    queryTerms,
    termText,
    typedTerms,
    suggest: (input) => input,
    userTags: async () => ({ tags: [] }),
    fieldText: (_, v) => String(v ?? ''),
    typeColour: () => '#888',
    localDay: (d) => d.toISOString().slice(0, 10),
    unanswered: () => null,
    failed: (message, error, retry) => {
      console.error(`${message}:`, error);
      return new FakeElement('div', { class: 'notice' }, [`${message}: ${error.message}`, retry ? new FakeElement('button', { text: 'Retry', onclick: retry }) : null]);
    },
    showItem: () => {},
    showEntry: () => {},
    mediaTypes: async () => [BOOKS],
    pluginNames: async () => ({ shelf: 'Shelf' }),
    libraryPage: async () => ({ rows: [], total: 0, offset: 0, facets: {}, fields: [], failures: [] }),
    calendar: async (...args) => { asked.push(['calendar', ...args]); return { entries: [], failures: [] }; },
    shelves: async () => [],
    ...over,
  };
  // The rows above the library, empty unless a test answers them (`onShelf`).
  const { libraryPage } = host;
  host.libraryPage = async (q) => (q.limit === ROW ? (over.onShelf ? over.onShelf(q) : { rows: [], total: 0, failures: [] }) : libraryPage(q));
  return { host, asked };
}

/** The screen, connected to `host` and settled. */
async function shown(host) {
  const view = new View();
  view.palantarr = host;
  await view.connectedCallback();
  await new Promise((r) => setTimeout(r, 0));
  return view;
}

/** console.error, quieted and kept, for the test. */
function errors(t) {
  const told = [];
  t.mock.method(console, 'error', (...args) => told.push(args.join(' ')));
  return told;
}

test("media types that can't be read are said so, with a retry, not taken for none", async (t) => {
  const told = errors(t);
  let failing = true;
  const { host } = fakeHost({ mediaTypes: async () => { if (failing) throw new Error('offline'); return [BOOKS]; } });
  const view = await shown(host);
  assert.match(view.textContent, /Couldn't load the media types: offline/);
  assert.doesNotMatch(view.textContent, /No media yet/);
  assert.equal(told.length, 1);

  failing = false;
  const retry = view.all().find((e) => e.attrs.text === 'Retry');
  await retry.attrs.onclick();
  await new Promise((r) => setTimeout(r, 0));
  assert.doesNotMatch(view.textContent, /Couldn't load/);
});

test("plugin names that can't be read are said so", async (t) => {
  const told = errors(t);
  const { host } = fakeHost({ pluginNames: async () => { throw new Error('down'); } });
  const view = await shown(host);
  assert.match(view.textContent, /Couldn't load the plugins' names: down/);
  assert.equal(told.length, 1);
});

test("a linked item that can't be looked up is said so", async (t) => {
  const told = errors(t);
  let calls = 0;
  const page = async () => {
    calls += 1;
    if (calls > 1) throw new Error('gone');
    return { rows: [], total: 0, offset: 0, facets: {}, fields: [], failures: [] };
  };
  const { host } = fakeHost({ params: { open: 'shelf:book:b1' }, libraryPage: page });
  const view = await shown(host);
  assert.match(view.textContent, /Couldn't open the linked item: gone/);
  assert.equal(told.length, 1);
});

test("what's coming up is asked of the media type's own plugins", async () => {
  const kept = { getJson: () => ({ mode: 'coming' }), setJson: () => {} };
  const { host, asked } = fakeHost({ params: { type: 'book' }, storage: () => kept });
  await shown(host);
  assert.equal(asked.length, 1);
  assert.equal(asked[0][3], 'book');
});

test("a cover without art shows its media type's own icon and its file's extension, as given", async () => {
  const item = { plugin: 'shelf', media_type: 'book', id: 'b1', title: 'Dune', files: [{ name: 'dune.cbz' }], available: true };
  const { host } = fakeHost({
    params: { type: 'book' },
    libraryPage: async () => ({ rows: [item], total: 1, offset: 0, facets: {}, fields: [], failures: [] }),
  });
  const view = await shown(host);
  const blank = view.all().find((e) => (e.attrs.class || '').includes('cover-blank'));
  const images = blank.all().filter((e) => e.tag === 'img').map((e) => e.attrs.src);
  assert.ok(images.length > 0);
  assert.deepEqual([...new Set(images)], [BOOKS.icon]);
  assert.match(blank.textContent, /CBZ/);
});

const GENRE = { id: 'genre', label: 'Genres', kind: 'tags' };

test("a route's q is the library's query, over every media type", async () => {
  const asked = [];
  const kept = { getJson: () => ({ q: 'dune', types: ['book'], filters: { genre: 'x' } }), setJson: () => {} };
  const { host } = fakeHost({
    params: { q: 'genre:Horror' },
    storage: () => kept,
    libraryPage: async (q) => { asked.push(q); return { rows: [], total: 0, offset: 0, facets: {}, fields: [GENRE], failures: [] }; },
  });
  await shown(host);
  assert.equal(asked[0].q, 'genre:Horror');
  assert.equal(asked[0].media_types, undefined);
  assert.equal(asked[0]['filter.genre'], undefined);
});

/** The books, opened by a route's `params` over what was `kept`: what's
 *  asked for, and what's kept after. */
async function browsedTo(params, kept) {
  const asked = [];
  let slot = kept;
  const { host } = fakeHost({
    params: { type: 'book', ...params },
    storage: () => ({ getJson: () => slot, setJson: (s) => { slot = s; } }),
    libraryPage: async (q) => { asked.push(q); return { rows: [], total: 0, offset: 0, facets: { fields: { genre: { Horror: 2 } } }, fields: [GENRE], failures: [] }; },
  });
  const view = await shown(host);
  return { view, asked, kept: () => slot };
}

test("a route's filter.<field> is all the library is filtered by, and says so in its toolbar", async () => {
  const { view, asked } = await browsedTo({ 'filter.genre': 'horror' }, { q: 'dune', have: 'yes', filters: { author: 'x' }, sort: 'year' });
  const { q, have, sort } = asked[0];
  assert.deepEqual([asked[0]['filter.genre'], asked[0]['filter.author'], q, have, sort], ['horror', undefined, undefined, undefined, 'year']);
  const pick = view.all().find((e) => e.attrs['aria-label'] === 'Filter by Genres');
  assert.deepEqual(pick.children.filter((o) => 'selected' in o.attrs).map((o) => o.attrs.value), ['Horror']);
  const gone = await browsedTo({ 'filter.genre': 'Western' }, {});
  const still = gone.view.all().find((e) => e.attrs['aria-label'] === 'Filter by Genres');
  assert.deepEqual(still.children.filter((o) => 'selected' in o.attrs).map((o) => o.attrs.value), ['Western']);
});

test("a route's group is what the library is grouped by, with no shelves above it", async () => {
  const { view, asked } = await browsedTo({ group: 'genre' }, { filters: { author: 'x' }, group: '' });
  assert.deepEqual([asked[0].group, asked[0]['filter.author']], ['genre', undefined]);
  assert.equal(view.shelves.shown, false);
});

test('the library keeps what was chosen in it over a visit filtered by its route, and the look chosen meanwhile', async () => {
  const { view, kept } = await browsedTo({ 'filter.genre': 'Horror' }, { q: 'dune', filters: { author: 'x' }, view: 'covers' });
  view.set({ view: 'table' });
  assert.deepEqual([kept().q, kept().filters, kept().view], ['dune', { author: 'x' }, 'table']);
});

test('a query matching nothing names the terms that match nothing alone, each to remove', async () => {
  const totals = { 'genre:Horror': 2, 'genre:Western': 0 };
  const { host } = fakeHost({
    params: { q: 'genre:Horror genre:Western' },
    libraryPage: async (q) => ({ rows: [], total: totals[q.q] ?? 0, offset: 0, facets: {}, fields: [GENRE], failures: [] }),
  });
  const view = await shown(host);
  await new Promise((r) => setTimeout(r, 0));
  assert.match(view.textContent, /Nothing matches/);
  assert.match(view.textContent, /Genres: Western matches nothing/);
  assert.doesNotMatch(view.textContent, /Genres: Horror matches nothing/);
  assert.ok(view.all().some((e) => e.attrs['aria-label'] === 'Remove Genres: Western'));
});

test("terms that can't be checked are said so, with a retry", async (t) => {
  const told = errors(t);
  const { host } = fakeHost({
    params: { q: 'genre:Western' },
    libraryPage: async (q) => {
      if (q.limit === 1) throw new Error('down');
      return { rows: [], total: 0, offset: 0, facets: {}, fields: [GENRE], failures: [] };
    },
  });
  const view = await shown(host);
  await new Promise((r) => setTimeout(r, 0));
  assert.match(view.textContent, /Couldn't check which terms match nothing: down/);
  assert.equal(told.length, 1);
});

const TAG = { id: 'tag', label: 'Tags', kind: 'tags' };

test("each term's tag has the shell's tag actions beside its chip, but the user's own tags", async () => {
  const placed = [];
  const { host } = fakeHost({
    params: { q: 'genre:Horror tag:cosy' },
    libraryPage: async () => ({ rows: [], total: 0, offset: 0, facets: {}, fields: [GENRE, TAG], failures: [] }),
    slot: (id, context) => { placed.push([id, context]); return new FakeElement('span', { class: 'fill-slot' }); },
  });
  const view = await shown(host);
  await new Promise((r) => setTimeout(r, 0));
  assert.deepEqual(placed[0], ['tag.action', { prefix: 'genre', value: 'Horror' }]);
  assert.ok(placed.every(([, c]) => c.prefix !== 'tag'), 'no action on a tag of the user\'s own');
  const chip = view.all().find((e) => (e.attrs.class || '').includes('term-chip') && /Genres: Horror/.test(e.textContent));
  assert.ok(chip, 'the chip is kept');
  assert.ok(view.all().some((e) => e.attrs['aria-label'] === 'Remove Genres: Horror'), 'and its ×');
  assert.ok(view.all().some((e) => e.attrs.class === 'fill-slot'), 'the actions are placed');
});

test('a framed screen, with no slots, draws its chips without actions', async () => {
  const { host } = fakeHost({
    params: { q: 'genre:Horror' },
    libraryPage: async () => ({ rows: [], total: 0, offset: 0, facets: {}, fields: [GENRE], failures: [] }),
  });
  const view = await shown(host);
  assert.ok(view.all().some((e) => e.attrs['aria-label'] === 'Remove Genres: Horror'));
});

// --- The bar at phone width ---
// Narrow screens show the type chips, the title box and a "Filters" button;
// `.lib-extra` is what the button shows, `.lib-wide` what only a wide one has.

const FACETS = { plugins: { shelf: 2, crate: 1 }, fields: { genre: { Horror: 1 } } };
const FIELDS = [{ ...GENRE, filter: true }];
const has = (node, name) => (node.attrs.class || '').split(' ').includes(name);

/** The root screen with `state` kept, and what it asked for. */
async function barred(state = {}, over = {}) {
  const asked = [];
  let slot = state;
  const { host } = fakeHost({
    storage: () => ({ getJson: () => slot, setJson: (s) => { slot = s; } }),
    libraryPage: async (q) => { asked.push(q); return { rows: [], total: 0, offset: 0, facets: FACETS, fields: FIELDS, failures: [] }; },
    ...over,
  });
  const view = await shown(host);
  return { view, asked };
}

const filtersButton = (view) => view.all().find((e) => has(e, 'lib-filters'));
const clearButton = (view) => view.all().find((e) => e.tag === 'button' && e.attrs.text === 'Clear');
const settle = () => new Promise((r) => setTimeout(r, 0));

test('at phone width only the title box and a Filters button are outside what the button shows', async () => {
  const { view } = await barred();
  const button = filtersButton(view);
  assert.equal(button.tag, 'button');
  assert.equal(button.attrs.type, 'button');
  assert.equal(button.attrs.text, 'Filters');
  assert.equal(button.attrs['aria-expanded'], 'false');
  const bar = view.toolbar.all();
  const outside = bar.filter((e) => ['select', 'button', 'a'].includes(e.tag) && !has(e, 'lib-extra'));
  assert.deepEqual(outside, [button]);
  const count = bar.find((e) => e.attrs.text === '0 shown');
  assert.ok(count && !has(count, 'lib-extra'), 'the number shown stays');
  // Every plugin's choice: among the chips when wide, behind the button when narrow.
  const from = view.all().filter((e) => e.attrs['aria-label'] === 'From');
  assert.deepEqual(from.map((e) => [has(e, 'lib-wide'), has(e, 'lib-extra')]), [[true, false], [false, true]]);
});

test('the Filters button counts every filter set, one with no control of its own too', async () => {
  const { view } = await barred({ q: 'dune', have: 'yes', plugin: 'shelf', filters: { genre: 'Horror', gone: 'x', unset: '' }, sort: 'genre' });
  assert.equal(filtersButton(view).attrs.text, 'Filters (4)');
});

test('the count follows a choice at once, though the list then fails to load', async (t) => {
  errors(t);
  let failing = false;
  const { view } = await barred({}, {
    libraryPage: async () => {
      if (failing) throw new Error('down');
      return { rows: [], total: 0, offset: 0, facets: FACETS, fields: FIELDS, failures: [] };
    },
  });
  failing = true;
  view.set({ have: 'yes' });
  await settle();
  assert.equal(filtersButton(view).attrs.text, 'Filters (1)');
});

test('pressing Filters shows the rest, stays open as the list reloads, and hides it again', async () => {
  const { view } = await barred();
  const button = filtersButton(view);
  button.attrs.onclick();
  assert.equal(button.attrs['aria-expanded'], 'true');
  assert.equal(view.toolbar.attrs['data-filters'], 'open');
  view.set({ have: 'yes' });
  await settle();
  assert.equal(filtersButton(view), button, 'one button for the screen');
  assert.equal(button.attrs['aria-expanded'], 'true');
  button.attrs.onclick();
  assert.equal(button.attrs['aria-expanded'], 'false');
  assert.equal(view.toolbar.attrs['data-filters'], 'closed');
});

test('the Filters button keeps its focus as the list reloads under it', async () => {
  const { view } = await barred();
  const button = filtersButton(view);
  let focused = 0;
  button.focus = () => { focused += 1; };
  button.ownerDocument = { activeElement: button };
  view.set({ have: 'yes' });
  await settle();
  assert.equal(focused, 1);
});

test('Clear shows while anything is set, clears every filter, and leaves focus on Filters', async () => {
  const none = await barred();
  assert.equal(clearButton(none.view), undefined);

  const { view, asked } = await barred({ q: 'dune', have: 'yes', plugin: 'shelf', filters: { genre: 'Horror' } });
  const button = filtersButton(view);
  let focused = 0;
  button.focus = () => { focused += 1; };
  const clear = clearButton(view);
  assert.ok(has(clear, 'lib-extra') && has(clear, 'lib-narrow'));
  clear.attrs.onclick();
  await settle();
  assert.ok(focused >= 1);
  assert.equal(button.attrs.text, 'Filters');
  const last = asked.at(-1);
  assert.deepEqual([last.q, last.have, last.plugins, last['filter.genre']], [undefined, undefined, undefined, undefined]);
});

test("what's coming up has the same button, its view choice behind it", async () => {
  const { host } = fakeHost({ params: { type: 'book' }, storage: () => ({ getJson: () => ({ mode: 'coming', q: 'dune', have: 'yes' }), setJson: () => {} }) });
  const view = await shown(host);
  const button = filtersButton(view);
  // Have it narrows the library, not what's coming up: nothing to count.
  assert.equal(button.attrs.text, 'Filters');
  assert.ok(has(view.all().find((e) => e.attrs['aria-label'] === 'Show as'), 'lib-extra'));
  assert.ok(clearButton(view), 'and Clear, for the title typed');
});

test("the plugins' names reach the choice behind Filters when they come after the list", async () => {
  let come;
  const { view } = await barred({}, { pluginNames: () => new Promise((r) => { come = r; }) });
  come({ shelf: 'Shelf' });
  await settle();
  const choice = view.toolbar.all().find((e) => e.attrs['aria-label'] === 'From');
  assert.match(choice.textContent, /Shelf \(2\)/);
});

// --- How it's shown ---

const ZINES = [
  { plugin: 'shelf', media_type: 'book', id: '1', title: 'Night Zine', subtitle: 'Ada Vale', available: true, image: '/a.png', fields: { genre: 'Horror', pages: 90 } },
  { plugin: 'shelf', media_type: 'book', id: '2', title: 'Day Zine', available: false, fields: { genre: 'Comedy' } },
];
const DETAILS = [{ ...GENRE, filter: true }, { id: 'pages', label: 'Pages', kind: 'number' }];
const named = (view, label) => view.all().find((e) => e.attrs['aria-label'] === label);
const pressed = (view, label) => view.all().find((e) => e.tag === 'button' && e.attrs.text === label);
const option = (view, label) => view.all().find((e) => e.tag === 'label' && e.textContent.trim() === label).all().find((e) => e.tag === 'input');

/** The books' screen with ZINES in it, `state` kept and what's kept since. */
async function shelf(state = {}, over = {}) {
  let slot = state;
  let reads = 0;
  const { host } = fakeHost({
    params: { type: 'book' },
    storage: () => ({ getJson: () => slot, setJson: (s) => { slot = s; } }),
    libraryPage: async () => { reads += 1; return { rows: ZINES, total: 2, offset: 0, facets: FACETS, fields: DETAILS, failures: [] }; },
    ...over,
  });
  const view = await shown(host);
  return { view, kept: () => slot, reads: () => reads };
}

test("the covers' size follows its slider as it moves, is kept, and asks the server for nothing", async () => {
  const { view, kept, reads } = await shelf();
  const before = view.list.attrs.style;
  const slider = named(view, 'Cover size');
  assert.equal(slider.attrs.type, 'range');
  slider.attrs.oninput({ target: { value: slider.attrs.max } });
  assert.notEqual(view.list.attrs.style, before);
  assert.equal(kept().size, Number(slider.attrs.max));
  assert.equal(reads(), 1);
  assert.equal(named(view, 'Cover size'), slider, 'the slider being dragged is not replaced');
});

test('a size kept as anything else is the usual one', async () => {
  const usual = (await shelf()).view.list.attrs.style;
  for (const size of [-1, 99, 1.5, '3;color:red', null]) assert.equal((await shelf({ size })).view.list.attrs.style, usual, String(size));
});

test('a list has each item in a row: its title, what it is by, its details, and whether it is had', async () => {
  const { view } = await shelf({ view: 'list' });
  const rows = view.all().filter((e) => has(e, 'lib-row'));
  assert.equal(rows.length, 2);
  for (const said of ['Night Zine', 'Ada Vale', 'Horror', 'Pages', '90']) assert.ok(rows[0].textContent.includes(said), said);
  assert.ok(rows[1].textContent.includes('Wanted') || rows[1].textContent.includes('No'), rows[1].textContent);
  assert.ok(!rows[1].textContent.includes('Pages'), 'a detail it has no value for is left out');
  assert.ok(named(view, 'Cover size'), "the list's art is sized too");
});

test("the table has no size to set", async () => {
  const { view } = await shelf({ view: 'table' });
  assert.equal(named(view, 'Cover size'), undefined);
});

test('titles under the covers can be left out', async () => {
  const { view, kept } = await shelf();
  pressed(view, 'View').attrs.onclick();
  option(view, 'Titles under covers').attrs.onchange({ target: { checked: false } });
  assert.equal(kept().titles, false);
  assert.ok(has(view.list, 'no-titles'));
  assert.equal((await shelf({ titles: false })).view.list.attrs.class, view.list.attrs.class);
});

test('the details a list and a table show are chosen, and a new one shows', async () => {
  for (const as of ['list', 'table']) {
    const { view, kept } = await shelf({ view: as });
    pressed(view, 'View').attrs.onclick();
    option(view, 'Pages').attrs.onchange({ target: { checked: false } });
    await settle();
    assert.deepEqual(kept().hidden, ['pages']);
    assert.ok(!view.list.textContent.includes('Pages'), as);
    assert.ok(view.list.textContent.includes('Horror'), as);
    const again = (await shelf(kept())).view;
    pressed(again, 'View').attrs.onclick();
    assert.deepEqual([option(again, 'Pages').attrs.checked, option(again, 'Genres').attrs.checked], [undefined, true]);
  }
});

test("what's coming up is a list too", async () => {
  const at = new Date(Date.now() + 5 * 86400000).toISOString();
  const { view } = await shelf({ view: 'list', mode: 'coming' }, {
    calendar: async () => ({ entries: [{ plugin: 'shelf', media_type: 'book', id: 'c', title: 'Sooner Issue', label: 'Release', at }], failures: [] }),
  });
  const row = view.all().find((e) => has(e, 'lib-row'));
  assert.ok(row.textContent.includes('Sooner Issue') && row.textContent.includes('Release'), row.textContent);
});

test('nothing breaks where nothing can be kept', async () => {
  const { view } = await shelf({}, { storage: undefined });
  named(view, 'Cover size').attrs.oninput({ target: { value: '1' } });
  assert.ok(view.list.attrs.style);
});

// --- Shelves ---

const pageOf = (...titles) => ({ rows: titles.map((title) => ({ ...ZINES[0], id: title, title })), total: titles.length, failures: [] });
const rowsShown = (view) => view.shelves.rows.all().filter((e) => e.tag === 'section').map((e) => e.attrs['aria-label']);
const labelled = (view, label) => view.all().find((e) => e.attrs['aria-label'] === label);
const mystery = { id: 's1', media_type: 'book', label: 'Mysteries', q: '', owned: '', filters: { genre: 'Mystery' } };

/** A host keeping the user's own shelves, starting with `own`. */
function keeping(own = []) {
  const kept = { own, said: [] };
  return [kept, {
    shelves: async () => kept.own,
    saveShelves: async (list) => { kept.own = list; },
    toast: (text) => kept.said.push(text),
  }];
}

test('a shelf is above the library only when it has something, and each asks for its own', async () => {
  const asked = [];
  const { view } = await shelf({}, {
    ...keeping([mystery, { ...mystery, id: 's2', label: 'Empty', filters: { genre: 'None' } }])[1],
    onShelf: async (q) => { asked.push(q); return q.shelf === 'finished' || q['filter.genre'] === 'None' ? pageOf() : pageOf('One'); },
  });
  await settle();
  assert.deepEqual(rowsShown(view), ['In progress', 'Recently added', 'Mysteries']);
  assert.deepEqual(asked.map((q) => q.shelf || q['filter.genre']), ['in_progress', 'finished', 'added', 'Mystery', 'None']);
  assert.ok(asked.every((q) => q.media_types === 'book'));
});

test('"See all" filters the library by the shelf, in the view set, latest first until sorted; Clear brings back the order and the rows', async () => {
  const asked = [];
  const { view, kept } = await shelf({ view: 'list', sort: 'year', dir: 'desc' }, {
    onShelf: async () => pageOf('One'),
    libraryPage: async (q) => { asked.push(q); return { rows: ZINES, total: 2, offset: 0, facets: FACETS, fields: DETAILS, failures: [] }; },
  });
  await settle();
  labelled(view, 'See all: In progress').attrs.onclick();
  await settle();
  assert.deepEqual([asked.at(-1).shelf, asked.at(-1).sort, kept().view], ['in_progress', undefined, 'list']);
  assert.deepEqual(rowsShown(view), [], 'the rows give way to it');
  labelled(view, 'Sort by').attrs.onchange({ target: { value: 'title' } });
  await settle();
  assert.deepEqual([asked.at(-1).shelf, asked.at(-1).sort], ['in_progress', 'title']);
  clearButton(view).attrs.onclick({ preventDefault() {} });
  await settle();
  assert.deepEqual([asked.at(-1).shelf, asked.at(-1).sort, asked.at(-1).dir], [undefined, 'year', 'desc']);
  assert.ok(rowsShown(view).includes('In progress'));
});

test('a shelf in the route is the one opened: one of every library\'s, or the user\'s own; one gone, the library', async () => {
  const opened = async (id) => {
    const { kept } = await shelf({ q: 'left here' }, { ...keeping([mystery])[1], params: { type: 'book', shelf: id } });
    return [kept().shelf, kept().filters, kept().q];
  };
  assert.deepEqual(await opened('added'), ['added', {}, '']);
  assert.deepEqual(await opened('s1'), ['', { genre: 'Mystery' }, '']);
  assert.deepEqual(await opened('gone'), ['', {}, 'left here']);
});

test('what the filters show is saved as a shelf, renamed, moved and removed', async () => {
  const [kept, host] = keeping([mystery]);
  let answer = '  Horror to read ';
  const asked = [];
  const { view } = await shelf({ filters: { genre: 'Horror' }, have: 'yes' }, {
    ...host, prompt: async (_, value) => { asked.push(value); return answer; }, confirm: async () => true,
  });
  pressed(view, 'Save as shelf').attrs.onclick();
  await settle();
  assert.deepEqual(asked, ['Horror'], 'named after its filters');
  assert.deepEqual(kept.own.map((s) => [s.label, s.filters.genre, s.owned]), [['Mysteries', 'Mystery', ''], ['Horror to read', 'Horror', 'yes']]);
  pressed(view, 'View').attrs.onclick();
  labelled(view, 'Move up Horror to read').attrs.onclick();
  await settle();
  assert.deepEqual(kept.own.map((s) => s.label), ['Horror to read', 'Mysteries']);
  answer = 'Frights';
  labelled(view, 'Rename Horror to read').attrs.onclick();
  await settle();
  assert.deepEqual(kept.own.map((s) => s.label), ['Frights', 'Mysteries']);
  answer = '  ';
  labelled(view, 'Rename Frights').attrs.onclick();
  await settle();
  assert.equal(kept.own[0].label, 'Frights', 'a blank name changes nothing');
  labelled(view, 'Remove Frights').attrs.onclick();
  await settle();
  assert.deepEqual(kept.own, [mystery]);
});

test("a shelf that couldn't be saved is said, and stays as it was", async (t) => {
  errors(t);
  const [kept, host] = keeping([mystery]);
  const { view } = await shelf({ q: 'night' }, { ...host, prompt: async () => 'Nights', saveShelves: async () => { throw new Error('full'); } });
  pressed(view, 'Save as shelf').attrs.onclick();
  await settle();
  assert.deepEqual([kept.own, kept.said], [[mystery], ["Couldn't save your shelves: full"]]);
});

test('a shelf is hidden and shown from the view options, and it is kept', async () => {
  const { view, kept } = await shelf({}, { onShelf: async () => pageOf('One') });
  await settle();
  pressed(view, 'View').attrs.onclick();
  option(view, 'Finished').attrs.onchange({ target: { checked: false } });
  await settle();
  assert.deepEqual([rowsShown(view), kept().hiddenShelves], [['In progress', 'Recently added'], ['finished']]);
  option(view, 'Finished').attrs.onchange({ target: { checked: true } });
  await settle();
  assert.deepEqual(rowsShown(view), ['In progress', 'Finished', 'Recently added']);
});

test("a shelf that can't be drawn says so in its place, not that it's still loading", async (t) => {
  const told = errors(t);
  const { host } = fakeHost({ onShelf: (q) => (q.shelf === 'finished' ? { rows: null, total: 2, failures: [] } : { rows: [], total: 0, failures: [] }) });
  const view = await shown(host);
  assert.match(view.textContent, /Couldn't load Finished: /);
  assert.equal(told.length, 1);
});

test("a shelf that can't be read says so in its place with a Retry; a source that didn't answer it is named with the page's", async (t) => {
  errors(t);
  let down = true;
  const said = [];
  const { view } = await shelf({}, {
    onShelf: async (q) => {
      if (q.shelf === 'finished' && down) throw new Error('down');
      return { ...pageOf('One'), failures: q.shelf === 'in_progress' ? [{ plugin: 'player', error: 'late' }] : [] };
    },
    unanswered: (failures) => { said.push(failures.map((f) => f.plugin)); return null; },
  });
  await settle();
  assert.match(view.shelves.rows.textContent, /Couldn't load Finished: down/);
  assert.deepEqual(said.at(-1), ['player']);
  down = false;
  view.shelves.rows.all().find((e) => e.attrs.text === 'Retry').attrs.onclick();
  await settle();
  assert.deepEqual(rowsShown(view), ['In progress', 'Finished', 'Recently added']);
});

// --- Continue, Home's widget ---

const Library = View;
await import('../ui/continue.js');
const Continue = View;
View = Library;

test('Continue opens what the user is partway through, and says how far', async () => {
  const opened = [];
  const page = { ...pageOf('One'), rows: [{ ...ZINES[0], progress: { position: 0.4, finished: false } }] };
  const { host } = fakeHost({
    params: { media_type: 'book' },
    libraryPage: async (q) => { assert.deepEqual([q.shelf, q.media_types], ['in_progress', 'book']); return page; },
    openItem: async (i) => opened.push(i.title),
    readAll: async (reads) => ({ values: Object.fromEntries(await Promise.all(Object.entries(reads).map(async ([k, [p]]) => [k, await p]))) }),
  });
  const widget = new Continue();
  widget.palantarr = host;
  await widget.connectedCallback();
  const cover = widget.all().find((e) => (e.attrs.class || '').startsWith('cover') && e.tag === 'button');
  assert.match(cover.textContent, /40%/);
  await cover.attrs.onclick({ currentTarget: cover });
  assert.deepEqual(opened, [ZINES[0].title]);
});
