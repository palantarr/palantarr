// A byte size, as the app and every plugin screen show one: the SDK's
// `byte_size`. Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { bytes } from '../lib/el.js';

test('a size reads in binary units, as the server writes them', () => {
  assert.equal(bytes(512), '512 B');
  assert.equal(bytes(1536), '2 KiB');
  assert.equal(bytes(1048576 * 1.25), '1.3 MiB');
  assert.equal(bytes(1073741824 * 4.5), '4.5 GiB');
  assert.equal(bytes(1099511627776 * 2), '2.0 TiB');
  assert.equal(bytes(0), '0 B');
});

test('no size, or not one, reads as nothing', () => {
  for (const n of [null, undefined, '', -1, NaN, 'big']) assert.equal(bytes(n), '', String(n));
});
