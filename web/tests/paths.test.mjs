// A plugin's paths, as the app builds its URLs: run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { segments } from '../lib/paths.js';

test('each segment is encoded, the slashes kept', () => {
  assert.equal(segments('a/b c'), 'a/b%20c');
  assert.equal(segments('notes/100%'), 'notes/100%25');
  assert.equal(segments(''), '');
});

test('a dot segment never reaches the URL: fetch would resolve it out of the plugin', () => {
  for (const bad of ['..', '../../users', 'a/../../../settings/import', './x', 'a/./b', 'a//b', '/a', 'a/']) {
    assert.throws(() => segments(bad), /segment/, bad);
  }
});
