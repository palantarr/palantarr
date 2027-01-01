// This browser's storage, each user's own: run with
// `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { valueSlot } from '../lib/el.js';
import { userStorage } from '../lib/user-storage.js';

function memory() {
  const m = new Map();
  return { m, getItem: (k) => (m.has(k) ? m.get(k) : null), setItem: (k, v) => m.set(k, String(v)), removeItem: (k) => m.delete(k), key: (n) => [...m.keys()][n] ?? null, get length() { return m.size; } };
}

test("one user's state isn't another's on the same browser", () => {
  const store = memory();
  userStorage('ana@example.com', store).slot('lastRoute').set('calendar');
  assert.equal(userStorage('ana@example.com', store).slot('lastRoute').get(), 'calendar');
  assert.equal(userStorage('bo@example.com', store).slot('lastRoute').get(), null);
});

test('null removes; JSON reads back as it was, or null when it isn\'t JSON', () => {
  const store = memory();
  const s = userStorage('default', store).slot('tablefilters.plugins');
  s.setJson({ v: 1 });
  assert.deepEqual(s.getJson(), { v: 1 });
  s.set(null);
  assert.equal(store.m.size, 0);
  s.set('{nope');
  assert.equal(s.getJson(), null);
});

test('blocked storage reads nothing and keeps nothing, without throwing', () => {
  const blocked = { getItem() { throw new Error('denied'); }, setItem() { throw new Error('denied'); }, removeItem() { throw new Error('denied'); } };
  const s = userStorage('default', blocked).slot('x');
  s.set('1');
  assert.equal(s.get(), null);
});

test('no user yet is no storage, rather than a shared one', () => {
  const store = memory();
  userStorage(null, store).slot('x').set('1');
  assert.equal(store.m.size, 0);
  assert.equal(userStorage(undefined, store).slot('x').get(), null);
});

test("a plugin's value is its own, apart from another plugin's of the same name", () => {
  const store = memory();
  const mine = userStorage('default', store);
  mine.pluginSlot('shelf', 'state.books').setJson({ q: 'dune' });
  assert.deepEqual(mine.pluginSlot('shelf', 'state.books').getJson(), { q: 'dune' });
  assert.equal(mine.pluginSlot('other', 'state.books').get(), null);
  assert.equal(mine.slot('state.books').get(), null);
});

// --- What a framed screen keeps, through the shell ---

test("a framed screen is given what its plugin kept, the user's own, and nothing else", () => {
  const store = memory();
  const mine = userStorage('ana@example.com', store);
  mine.pluginSlot('shelf', 'state.books').set('1');
  mine.pluginSlot('shelf', 'size').set('2');
  mine.pluginSlot('shelfish', 'size').set('3');
  mine.slot('lastRoute').set('calendar');
  userStorage('bo@example.com', store).pluginSlot('shelf', 'size').set('4');
  assert.deepEqual(mine.framedPlugin('shelf').all(), { 'state.books': '1', size: '2' });
  assert.deepEqual(userStorage(null, store).framedPlugin('shelf').all(), {});
});

test('what a framed screen keeps is there for its next, and null removes it', () => {
  const store = memory();
  const kept = userStorage('ana@example.com', store).framedPlugin('shelf');
  kept.keep('size', '5');
  assert.equal(userStorage('ana@example.com', store).pluginSlot('shelf', 'size').get(), '5');
  kept.keep('size', null);
  assert.equal(store.m.size, 0);
});

test('a framed screen keeps text only, and not without limit', () => {
  const store = memory();
  const kept = userStorage('ana@example.com', store).framedPlugin('shelf');
  assert.throws(() => kept.keep('size', { a: 1 }), /text/);
  assert.throws(() => kept.keep('x'.repeat(201), '1'), /name/);
  assert.throws(() => kept.keep('size', 'x'.repeat(64 * 1024 + 1)), /64 KiB/);
  for (let n = 0; n < 50; n += 1) kept.keep(`n${n}`, '1');
  assert.throws(() => kept.keep('one more', '1'), /50/);
  kept.keep('n0', '2');
  assert.equal(kept.all().n0, '2', 'one it has can still change');
});

test('a slot over any get and set reads JSON as it was kept', () => {
  let value = null;
  const slot = valueSlot(() => value, (v) => { value = v; });
  slot.setJson({ size: 3 });
  assert.deepEqual([value, slot.getJson()], ['{"size":3}', { size: 3 }]);
  slot.setJson(null);
  assert.equal(value, null);
  slot.set('{nope');
  assert.equal(slot.getJson(), null);
});
