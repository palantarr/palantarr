// The Services screen against a fake host and a minimal DOM: what it says
// with no tiles, and of the plugins that gave none. Run with
// `node --test plugins/dashboard/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { pictureBy } from '../../../web/lib/el.js';

/** `nodes` as children: nested lists flattened, nothing left out. */
const kept = (nodes) => nodes.flat(Infinity).filter((n) => n !== null && n !== undefined && n !== '' && n !== false);

/** An element as far as the screen uses one: attributes, children, text. */
class FakeElement {
  constructor(tag = 'palantarr-dashboard', attrs = {}, children = []) {
    this.tag = tag;
    this.attrs = attrs;
    this.value = attrs.value || '';
    this.children = this.adopt(kept([children]));
    this.focused = false;
  }

  /** `nodes`, each now a child of this one. */
  adopt(nodes) {
    for (const n of nodes) if (typeof n !== 'string') n.parent = this;
    return nodes;
  }

  replaceChildren(...nodes) { this.children = this.adopt(kept(nodes)); }

  append(...nodes) { this.children.push(...this.adopt(kept(nodes))); }

  replaceWith(node) {
    const at = this.parent.children.indexOf(this);
    this.parent.children.splice(at, 1, ...this.parent.adopt([node]));
  }

  focus() { this.focused = true; }

  get textContent() {
    return (this.attrs.text || '') + this.children.map((c) => (typeof c === 'string' ? c : c.textContent)).join('');
  }

  set textContent(text) { this.attrs.text = text; this.children = []; }

  /** Every element under this one, this one first. */
  all() { return [this, ...this.children.filter((c) => typeof c !== 'string').flatMap((c) => c.all())]; }

  /** The button reading `text`, if there is one. */
  button(text) { return this.all().find((e) => e.tag === 'button' && e.textContent === text); }
}

let View;
globalThis.HTMLElement = FakeElement;
globalThis.customElements = { get: () => undefined, define: (_, cls) => { View = cls; } };
await import('../ui/dashboard.js');

const EMPTY = { title: null, groups: [], failures: [], sources: [], total_tiles: 0, manual_tiles: [], manual_groups: [] };
const NOT_SET_UP = 'not configured: Proxy URL (set PALANTARR_CONTAINERS_URL, or in Settings)';
const UNSET = { plugin: 'containers', error: NOT_SET_UP, kind: 'not_set_up' };

/** The screen, connected to a host answering `board` and recording what
 *  it's asked to do. */
async function shown(board, over = {}) {
  const asked = { navigate: [] };
  const view = new View();
  view.palantarr = {
    el: (tag, attrs, children) => new FakeElement(tag, attrs || {}, children || []),
    picture: pictureBy((tag, attrs) => new FakeElement(tag, attrs)),
    call: async () => board,
    pluginNames: async () => ({ containers: 'Containers', rack: 'Rack' }),
    // The host's shared notice, as far as what it's given: by name, and kind.
    unanswered: (failures, name) => (failures.length ? new FakeElement('div', { class: 'notice', text: failures.map((f) => `${name(f.plugin)} ${f.kind || 'unanswered'}`).join(', ') }) : null),
    failed: (message, error, retry) => new FakeElement('div', { class: 'notice' }, [`${message}: ${error.message}`, new FakeElement('button', { text: 'Retry', onclick: retry })]),
    navigate: (route) => asked.navigate.push(route),
    ...over,
  };
  view.connectedCallback();
  await new Promise((r) => setTimeout(r, 0));
  return { view, asked };
}

test('an admin with no tiles is offered "Add a service", which opens the editor at its first box', async () => {
  const { view } = await shown({ ...EMPTY, is_admin: true });
  assert.match(view.textContent, /No services yet\./);
  view.button('Add a service').attrs.onclick();
  assert.match(view.textContent, /Manage manual tiles/);
  const name = view.all().find((e) => e.attrs.placeholder === 'Service name (e.g. Media server)');
  assert.ok(name.focused);
});

test('an admin with no plugin adding tiles is told so, and sent to find one', async () => {
  const { view, asked } = await shown({ ...EMPTY, is_admin: true });
  assert.match(view.textContent, /No plugin that adds tiles is installed\./);
  view.button('Find one').attrs.onclick();
  assert.deepEqual(asked.navigate, ['#plugins']);
});

test('an admin is told which plugins add tiles, by name', async () => {
  const sources = [{ plugin: 'containers', tiles: 0, error: NOT_SET_UP }, { plugin: 'rack', tiles: 0 }];
  const { view } = await shown({ ...EMPTY, is_admin: true, sources });
  assert.match(view.textContent, /Plugins that add tiles: Containers, Rack\./);
});

test('a plugin that gave no tiles is told by the shared notice, as it failed, never with its error', async () => {
  const failures = [UNSET, { plugin: 'rack', error: 'HTTP 502: at http://10.0.0.5' }];
  for (const is_admin of [true, false]) {
    const { view } = await shown({ ...EMPTY, is_admin, failures });
    assert.match(view.textContent, /Containers not_set_up, Rack unanswered/);
    assert.doesNotMatch(view.textContent, /PALANTARR_CONTAINERS_URL|10\.0\.0\.5/);
  }
});

test('the server failing to ask for tiles is said, with a Retry', async () => {
  let calls = 0;
  const board = { ...EMPTY, is_admin: true, failures: [{ plugin: 'palantarr', error: 'dashboard.tiles: down' }] };
  const { view } = await shown(board, { call: async () => { calls += 1; return board; } });
  assert.match(view.textContent, /Couldn't ask for tiles: dashboard.tiles: down/);
  view.button('Retry').attrs.onclick();
  await new Promise((r) => setTimeout(r, 0));
  assert.equal(calls, 2);
});

test('someone else with no tiles is told an admin adds them, and offered no editor', async () => {
  const { view } = await shown({ ...EMPTY, is_admin: false, failures: [UNSET] });
  assert.match(view.textContent, /No services yet: an admin adds them\./);
  assert.equal(view.button('Add a service'), undefined);
  assert.equal(view.button('Edit tiles'), undefined);
});

test("names that can't be read are said, and ids stand in", async (t) => {
  const told = [];
  t.mock.method(console, 'error', (...args) => told.push(args.join(' ')));
  const sources = [{ plugin: 'rack', tiles: 0 }];
  const { view } = await shown({ ...EMPTY, is_admin: true, sources }, { pluginNames: async () => { throw new Error('down'); } });
  assert.match(view.textContent, /Plugins that add tiles: rack\./);
  assert.equal(told.length, 1);
});

const ICON = '/api/v1/plugins/dashboard/images/icon/manual/bmFz/5d1c0c4b2e8f7a10';

/** A board of one group of `tiles`. */
const boardOf = (tiles) => ({ ...EMPTY, is_admin: false, total_tiles: tiles.length, groups: [{ name: 'Media', order: 1, tiles }] });

test("a tile's icon is shown from the plugin's own images, or inline; any other is its initial", async () => {
  const { view } = await shown(boardOf([
    { id: 'a', name: 'Alpha', icon: ICON },
    { id: 'b', name: 'beta', icon: 'data:image/png;base64,AA==' },
    { id: 'c', name: 'gamma', icon: 'https://icons.example/c.png' },
    { id: 'd', name: 'delta' },
  ]));
  const icons = view.all().filter((e) => e.tag === 'img').map((e) => e.attrs.src);
  assert.deepEqual(icons, [ICON, 'data:image/png;base64,AA==']);
  const letters = view.all().filter((e) => e.attrs.class === 'db-letter').map((e) => e.attrs.text);
  assert.deepEqual(letters, ['G', 'D']);
});

test("an icon that can't be shown falls back to the tile's initial, and says why", async (t) => {
  const told = [];
  t.mock.method(console, 'error', (...args) => told.push(args.join(' ')));
  const { view } = await shown(boardOf([{ id: 'a', name: 'alpha', icon: ICON }]));
  const img = view.all().find((e) => e.tag === 'img');
  img.attrs.onerror({ target: img });
  assert.equal(view.all().find((e) => e.tag === 'img'), undefined);
  assert.equal(view.all().find((e) => e.attrs.class === 'db-letter').attrs.text, 'A');
  assert.equal(told.length, 1);
  assert.match(told[0], /alpha/);
});
