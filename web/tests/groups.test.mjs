// The Users page's groups: what each may do in plain words, and what an
// admin may give one. Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

import { PERMISSIONS, choices, groupLabels, mayDo, people } from '../lib/groups.js';

test('every permission the server has is explained, and no other', () => {
  const src = readFileSync(new URL('../../crates/server/src/users.rs', import.meta.url), 'utf8');
  const named = /pub fn name\(self\)[\s\S]*?\n {4}\}/.exec(src)[0];
  const server = [...named.matchAll(/=> "(\w+)"/g)].map((m) => m[1]).sort();
  assert.ok(server.includes('keep_offline'));
  assert.deepEqual(Object.keys(PERMISSIONS).sort(), server);
  for (const [name, { label, what }] of Object.entries(PERMISSIONS)) assert.ok(label && what, name);
});

test('what a group may do, in words: everything, some, or nothing', () => {
  assert.equal(mayDo({ permissions: Object.keys(PERMISSIONS) }), 'Everything');
  assert.equal(mayDo({ permissions: ['keep_offline', 'browse'] }), 'Browse, keep offline');
  assert.equal(mayDo({ permissions: [] }), 'Nothing');
  assert.equal(mayDo({ permissions: ['browse', 'from_a_newer_server'] }), 'Browse, from a newer server');
});

test('an admin chooses among what they hold, and may only take away the rest', () => {
  const holds = (p) => p === 'browse' || p === 'manage_users';
  const of = (list) => Object.fromEntries(list.map((c) => [c.name, [c.on, c.locked]]));
  const got = of(choices(['browse', 'request'], holds));
  assert.deepEqual(got.browse, [true, false]);
  assert.deepEqual(got.manage_users, [false, false]);
  assert.deepEqual(got.request, [true, false], 'theirs already: may be taken away');
  assert.deepEqual(got.run_fixes, [false, true], 'not the admin\'s to give');
});

test('a group reads by its label, one that is gone by its id', () => {
  const groups = [{ id: 'family-1', label: 'Family' }];
  assert.equal(groupLabels(['family-1', 'gone-2'], groups), 'Family, gone-2');
  assert.deepEqual([people(0), people(1), people(3)], ['nobody in it', '1 person', '3 people']);
});
