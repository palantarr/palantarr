// A plugin's settings as the admin's form reads them: run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { afterSave, fieldValue, forgotten, optionChoices, placeholder, settingInput, settingMissing, startingValue, typeChoices, unmetNeeds } from '../lib/plugin-settings.js';

test('a required setting with nothing to go on is missing', () => {
  assert.equal(settingMissing({ required: true, stored: false }), true);
  assert.equal(settingMissing({ required: true, source: 'missing' }), true);
  assert.equal(settingMissing({ required: true, source: 'invalid', stored: true }), true);
});

test('a setting is not missing when optional, set, or defaulted', () => {
  assert.equal(settingMissing({ required: false, source: 'missing' }), false);
  assert.equal(settingMissing({ required: true, stored: true }), false);
  assert.equal(settingMissing({ required: true, default: 'x' }), false);
  assert.equal(settingMissing({ required: true, source: 'env' }), false);
  assert.equal(settingMissing({ required: true, source: 'default' }), false);
});

test('a group is missing until any of it is set, and named as one need', () => {
  const feeds = { id: 'feeds', label: 'Feeds', required_group: 'source', source: 'missing' };
  const folder = { id: 'folder', label: 'Folder', required_group: 'source', source: 'missing' };
  const token = { id: 'token', label: 'Token', required: true, source: 'missing' };
  const all = [token, feeds, folder, { id: 'limit', label: 'Limit', source: 'missing' }];
  assert.equal(settingMissing(feeds, all), true);
  assert.deepEqual(unmetNeeds(all).map((n) => n.map((x) => x.id)), [['token'], ['feeds', 'folder']]);
  const set = [token, feeds, { ...folder, source: 'stored' }];
  assert.equal(settingMissing(feeds, set), false);
  assert.deepEqual(unmetNeeds(set).map((n) => n.map((x) => x.id)), [['token']]);
});

test('the form starts from what is stored, else the default', () => {
  assert.equal(startingValue({ value: false, default: true }), false);
  assert.equal(startingValue({ default: true }), true);
  assert.equal(startingValue({ default: 0 }), 0);
  assert.equal(startingValue({}), null);
});

test('a setting its environment sets starts empty: its value lives on the plugin', () => {
  assert.equal(startingValue({ source: 'env', default: true }), null);
});

test('a media type is picked by name, and one that went is kept as it was', () => {
  const types = [{ id: 'tape', name: 'Tapes' }, { id: 'book', name: 'Books' }];
  assert.deepEqual(typeChoices(types, 'book'), [['', 'Choose a media type'], ['book', 'Books'], ['tape', 'Tapes']]);
  assert.deepEqual(typeChoices(types, 'zine').at(-1), ['zine', 'zine (not here now)']);
  assert.deepEqual(typeChoices([{ id: 'a', name: 'Books' }, { id: 'b', name: 'Books' }]).slice(1), [['a', 'Books (a)'], ['b', 'Books (b)']]);
  assert.equal(typeChoices([types[0], ...types]).length, 3, 'one here and on the server followed, once');
  assert.deepEqual(typeChoices([], null), [['', 'No media types here yet']]);
});

const COVERS = [{ value: 'hard', label: 'Hardback' }, { value: 'soft', label: 'Paperback' }];

test('a setting with options is picked by label, and one it no longer has is kept as it was', () => {
  const labels = (x, value) => optionChoices(x, value).map((o) => [o.value, o.label]);
  assert.deepEqual(labels({ options: COVERS, default: 'soft' }, 'hard'), [['', 'Default (Paperback)'], ['hard', 'Hardback'], ['soft', 'Paperback']]);
  assert.deepEqual(labels({ options: COVERS, required: true })[0], ['', 'Choose one']);
  assert.deepEqual(labels({ options: COVERS })[0], ['', 'Not set']);
  assert.deepEqual(labels({ options: COVERS, default: 'soft', source: 'env' })[0], ['', 'Set by its environment']);
  assert.deepEqual(labels({ options: COVERS }, 'spiral').at(-1), ['spiral', 'spiral (not one of the choices)']);
});

test('a setting of several options is a box each, and says those ticked with commas between', () => {
  class Node {
    constructor(tag) { Object.assign(this, { tag, on: {}, children: [], checked: false, disabled: false }); }
    setAttribute() {}
    addEventListener(k, f) { this.on[k] = f; }
    append(...c) { this.children.push(...c); }
    get boxes() { return this.children.flatMap((c) => (c.tag === 'input' ? [c] : c.boxes || [])); }
    tick(on) { this.checked = on; this.on.input(); }
  }
  const had = globalThis.document;
  globalThis.document = { createElement: (tag) => new Node(tag) };
  try {
    const input = settingInput({ kind: 'text', options: COVERS, several: true }, { value: 'soft, spiral' });
    const [hard, soft, spiral] = input.boxes;
    assert.deepEqual([hard, soft, spiral].map((b) => b.checked), [false, true, true], 'one it no longer has is there to untick');
    assert.equal(input.value, 'soft, spiral', 'as it was until one is ticked, so nothing has changed');
    hard.tick(true);
    spiral.tick(false);
    assert.equal(input.value, 'soft,hard');
    [hard, soft].forEach((b) => b.tick(false));
    assert.equal(input.value, '');
  } finally { globalThis.document = had; }
});

test('a number field sends its number, or null when emptied', () => {
  const limit = { kind: 'number', label: 'Limit' };
  assert.deepEqual(fieldValue(limit, ' 12 '), { value: 12 });
  assert.deepEqual(fieldValue(limit, '1e3'), { value: 1000 });
  assert.deepEqual(fieldValue(limit, ''), { value: null });
});

test('a number the browser could not read, or JSON could not carry, is refused, not sent as empty', () => {
  const limit = { kind: 'number', label: 'Limit' };
  // "1e" typed: the input reads as empty, its validity as bad input.
  assert.deepEqual(fieldValue(limit, '', true), { error: 'Limit must be a number' });
  assert.deepEqual(fieldValue(limit, '1e999'), { error: 'Limit must be a number' });
  assert.deepEqual(fieldValue(limit, '-1e999'), { error: 'Limit must be a number' });
});

test('other fields send their text trimmed, a bool as one, and null when emptied', () => {
  assert.deepEqual(fieldValue({ kind: 'text' }, ' a b '), { value: 'a b' });
  assert.deepEqual(fieldValue({ kind: 'url' }, ''), { value: null });
  assert.deepEqual(fieldValue({ kind: 'bool' }, 'false'), { value: false });
  assert.deepEqual(fieldValue({ kind: 'bool' }, 'true'), { value: true });
});

test('an empty field shows its example, else its default, and a secret only whether it is set', () => {
  assert.equal(placeholder({ kind: 'text', example: '/downloads', default: '/d' }), '/downloads');
  assert.equal(placeholder({ kind: 'number', default: 0 }), '0');
  assert.equal(placeholder({ kind: 'text' }), '');
  assert.equal(placeholder({ kind: 'secret' }, false, 'Set: type to replace'), 'Not set');
  assert.equal(placeholder({ kind: 'secret' }, true, 'Set: type to replace'), 'Set: type to replace');
});

test('what was just saved counts as set before its plugin says so, and what was cleared as gone', () => {
  const view = [
    { id: 'url', label: 'Address', required: true, source: 'missing', stored: true },
    { id: 'key', label: 'Key', required: true, source: 'stored', stored: false },
    { id: 'limit', label: 'Limit', source: 'stored', stored: false, default: 5 },
    { id: 'left', label: 'Left', required: true, source: 'missing', stored: true },
  ];
  const now = afterSave(view, { url: 'http://one', limit: null });
  assert.deepEqual(now.map((x) => x.source), ['saved', 'missing', 'default', 'missing']);
  assert.deepEqual(unmetNeeds(now).map(([x]) => x.id), ['key', 'left']);
});

test('the keys a save clears are named before it: those not typed again when anything else changes', () => {
  const url = { id: 'url', label: 'Address', kind: 'url', value: 'http://one', stored: true };
  const key = { id: 'key', label: 'Key', kind: 'secret', stored: true };
  const all = [url, key, { id: 'limit', label: 'Limit', kind: 'number', default: 5 }];
  assert.deepEqual(forgotten(all, { url: 'http://two' }), ['Key']);
  assert.deepEqual(forgotten(all, { limit: 7 }), ['Key']);
  assert.deepEqual(forgotten(all, { url: 'http://two', key: 'again' }), []);
  // The same place, or cleared, points it nowhere else.
  assert.deepEqual(forgotten(all, { url: 'http://one/' }), []);
  assert.deepEqual(forgotten(all, { url: null }), []);
  assert.deepEqual(forgotten([url, { ...key, stored: false }], { url: 'http://two' }), []);
  assert.deepEqual(forgotten([url, { ...key, source: 'env' }], { url: 'http://two' }), []);
});

test('a list keeps the key of an entry left as it was, and clears that of one changed', () => {
  const fields = [{ id: 'name', label: 'Name', kind: 'text' }, { id: 'key', label: 'Key', kind: 'secret' }];
  const places = { id: 'places', label: 'Places', kind: 'list', fields, value: [{ name: 'First', __secrets: ['key'] }, { name: 'Second', __secrets: ['key'] }] };
  const token = { id: 'token', label: 'Token', kind: 'secret', stored: true };
  const all = [places, token];
  const [first, second] = [{ name: 'First', __keep_index: 0 }, { name: 'Second', __keep_index: 1 }];
  assert.deepEqual(forgotten(all, { places: [first, { ...second, name: 'Third' }] }), ['Places, entry 2: Key', 'Token']);
  assert.deepEqual(forgotten(all, { places: [first, { ...second, name: 'Third', key: 'again' }] }), ['Token']);
  assert.deepEqual(forgotten(all, { places: [second] }), ['Token']);
  assert.deepEqual(forgotten(all, { places: [first, { ...second, key: 'new' }] }), []);
  assert.deepEqual(forgotten([places, { id: 'on', label: 'On', kind: 'bool', value: true }], { on: false }), ['Places, entry 1: Key', 'Places, entry 2: Key']);
});
