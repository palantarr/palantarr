// What the data table shows of its rows: its filters, choices and sort. Run
// with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { matchesFilter, shownRows } from '../lib/table.js';

const columns = [
  { label: 'Name', value: (r) => r.name },
  { label: 'Size', value: (r) => r.size, sort: 'number' },
  { label: 'Tags', value: (r) => r.tags.join(', '), choiceValues: (r) => r.tags },
];
const rows = [
  { name: 'Beta', size: 2, tags: ['new'] },
  { name: 'alpha', size: undefined, tags: [] },
  { name: 'Gamma', size: 10, tags: ['old', 'new'] },
];
const view = (over = {}) => ({
  columns, rows, opts: {}, filters: ['', '', ''], choiceSel: [null, null, null], sortIndex: null, sortDir: 1, ...over,
});
const names = (t) => shownRows(t).map((r) => r.name);

test('a filter matches any comma term and excludes a ! one', () => {
  assert.ok(matchesFilter('active', 'active, resolved'));
  assert.ok(!matchesFilter('closed', '!closed'));
  assert.deepEqual(names(view({ filters: ['a, !gam', '', ''] })), ['Beta', 'alpha']);
});

test('a choice keeps a row with any picked value, a blank one included', () => {
  assert.deepEqual(names(view({ choiceSel: [null, null, new Set(['old'])] })), ['Gamma']);
  assert.deepEqual(names(view({ choiceSel: [null, null, new Set([''])] })), ['alpha']);
});

test('text sorts without case, numbers by value with a missing one last', () => {
  assert.deepEqual(names(view({ sortIndex: 0 })), ['alpha', 'Beta', 'Gamma']);
  assert.deepEqual(names(view({ sortIndex: 1, sortDir: -1 })), ['Gamma', 'Beta', 'alpha']);
  assert.deepEqual(names(view({ sortIndex: 1 })), ['Beta', 'Gamma', 'alpha']);
});

test("the caller's predicate applies before the rest", () => {
  assert.deepEqual(names(view({ opts: { predicate: (r) => r.size > 1 }, sortIndex: 0 })), ['Beta', 'Gamma']);
});
