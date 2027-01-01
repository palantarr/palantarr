// What goes in a copy of a user's data, and what they leave out: run with
// `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { leftOut, partRows } from '../lib/data-parts.js';

const PARTS = [
  { id: '@places', label: 'Places you got to', things: 6 },
  { id: 'arcade/saves', label: 'Saved games', plugin: 'Arcade', things: 2 },
  { id: 'arcade/notes', label: 'Notes', plugin: 'Arcade', things: 1 },
];

test('each plugin\'s parts are under it, after the server\'s own', () => {
  assert.deepEqual(partRows(PARTS).map((r) => [r.id, r.of]), [
    ['@places', undefined], ['arcade', undefined], ['arcade/saves', 'arcade'], ['arcade/notes', 'arcade'],
  ]);
});

test('what\'s left out and isn\'t here now can still be put back', () => {
  assert.deepEqual(partRows(PARTS, ['gone/lists', 'arcade']).at(-1), { id: 'gone/lists', label: 'gone/lists (nothing of it here now)' });
});

test('what\'s left out is said, a plugin once for all it keeps', () => {
  const rows = partRows(PARTS);
  assert.equal(leftOut(rows, new Set()), 'Everything goes in it');
  assert.equal(leftOut(rows, new Set(['@places', 'arcade/notes'])), 'Left out: Places you got to, Notes');
  assert.equal(leftOut(rows, new Set(['arcade', 'arcade/notes'])), 'Left out: Arcade');
});
