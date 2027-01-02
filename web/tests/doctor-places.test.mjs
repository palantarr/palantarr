// Where the Doctor says a failing check is resolved, as the buttons it gets.
// Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { placesOf } from '../lib/doctor-places.js';

const can = { manages: true, demo: false, store: true, name: (id) => id.toUpperCase() };
const at = (...resolves) => ({ id: 'a', ok: false, resolves });

test('each place is a button that names where it leads', () => {
  const c = at({ at: 'settings', plugin: 'acme' }, { at: 'plugin', plugin: 'films' }, { at: 'permissions', plugin: 'acme' }, { at: 'store', capability: 'thing.lookup' });
  assert.deepEqual(placesOf(c, can), [
    { label: 'ACME settings', open: { plugin: 'acme', at: 'settings' } },
    { label: 'Open FILMS', open: { plugin: 'films' } },
    { label: 'ACME permissions', open: { plugin: 'acme', at: 'permissions' } },
    { label: 'Find thing.lookup', href: '#plugins?capability=thing.lookup' },
  ]);
});

test('no button leads nowhere', () => {
  const c = at({ at: 'store', capability: 'thing.lookup' }, { at: 'settings', plugin: 'acme' });
  assert.deepEqual(placesOf(c, { ...can, manages: false }), [], 'for who may not manage plugins');
  assert.deepEqual(placesOf(c, { ...can, store: false }).map((p) => p.label), ['ACME settings'], 'with no store');
  assert.deepEqual(placesOf(at({ at: 'moon', plugin: 'acme' }, { at: 'toString' }), can), [], "a later server's place");
  assert.deepEqual(placesOf({ id: 'a', ok: false }, can), [], 'a check that names none');
  assert.deepEqual(placesOf(c, { ...can, demo: true }).map((p) => p.label), ['Find thing.lookup', 'Open ACME'], 'the demo has no settings to set');
});
