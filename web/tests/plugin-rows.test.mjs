// The Plugins page's own table, shown while no plugin store runs: run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { pluginRows } from '../lib/plugin-rows.js';

const live = (id, lastSeen, extra = {}) => ({ id, name: id, version: '1', last_seen_secs: lastSeen, ...extra });

test("a plugin's state is named as the store names it", () => {
  const rows = pluginRows([live('a', 0), live('b', 65), live('c', 66)]);
  assert.deepEqual(rows.map((r) => [r.id, r.state]), [['a', 'Running'], ['b', 'Running'], ['c', 'Not heard from']]);
});

test('one that is off is said to be, once heard from', () => {
  const off = { off: 'Off until an admin turns it on.' };
  assert.deepEqual(pluginRows([live('a', 0, off), live('b', 66, off)]).map((r) => r.state), ['Off', 'Not heard from']);
});

test('whatever a plugin adds alone, it reads as providing it', () => {
  const thing = [{ id: 'x', name: 'X', label: 'X', capability: 'x', title: 'X' }];
  for (const kind of ['media_types', 'offers', 'views', 'viewers', 'fills', 'slots', 'datasets', 'reports', 'frontends', 'jobs', 'docs']) {
    assert.equal(pluginRows([live('a', 0, { [kind]: thing })])[0].provides.length, 1, kind);
  }
});

test('what a plugin provides: its media types, the services it offers once each, its views and widgets', () => {
  const [row] = pluginRows([live('a', 0, {
    media_types: [{ id: 'movie', name: 'Movies' }],
    offers: [{ capability: 'library' }, { capability: 'library' }, { capability: 'calendar' }],
    views: [{ label: 'Shelf' }],
    fills: [{}, {}],
  })]);
  assert.deepEqual(row.provides, [
    { text: 'Movies', dot: 'movie' },
    { text: 'offers library, calendar' },
    { text: 'Shelf (view)' },
    { text: '2 widgets' },
  ]);
  assert.deepEqual(pluginRows([live('bare', 0)])[0].provides, []);
});
