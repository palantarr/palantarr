// The user's own shelves, as their settings keep them. Run with
// `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { EVERY_TYPE, shelvesOf, withShelves } from '../lib/shelves.js';

const shelf = (id, media_type, over = {}) => ({ id, media_type, label: id.toUpperCase(), q: '', owned: '', filters: {}, ...over });
const ids = (list) => list.map((s) => s.id);

test("one media type's shelves are changed without touching another's", () => {
  const all = [shelf('a', 'book'), shelf('m', 'map'), shelf('b', 'book'), shelf('r', EVERY_TYPE)];
  const moved = withShelves(all, 'book', [all[2], all[0]]);
  assert.deepEqual(ids(shelvesOf(moved, 'book')), ['b', 'a']);
  assert.deepEqual([ids(shelvesOf(moved, 'map')), ids(shelvesOf(moved, EVERY_TYPE))], [['m'], ['r']]);
  assert.deepEqual(ids(shelvesOf(withShelves(moved, 'book', []), 'book')), []);
});

test('a shelf saved for one type is that type\'s, whatever it says', () => {
  const all = withShelves([], 'book', [shelf('a', 'map')]);
  assert.deepEqual([ids(shelvesOf(all, 'book')), shelvesOf(all, 'map')], [['a'], []]);
});

test('only what a shelf has is kept, and one without a name or an id is none', () => {
  const [kept] = withShelves([], 'book', [shelf('a', 'book', { label: '  Nights ', filters: { genre: 'Horror', year: '', x: 3 }, shelf: 'added', more: 1 })]);
  assert.deepEqual(kept, { id: 'a', media_type: 'book', label: 'Nights', q: '', owned: '', filters: { genre: 'Horror' }, shelf: 'added' });
  assert.deepEqual(withShelves([], 'book', [shelf('a', 'book', { label: ' ' }), { label: 'No id' }, null]), []);
});

test('settings with none, or something else there, have none', () => {
  for (const none of [undefined, null, 'x', {}, [null, 3]]) assert.deepEqual(shelvesOf(none, 'book'), []);
});
