// A plugin screen's calls to its backend: GET reads and POST writes, the
// only methods the server routes. Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { api } from '../lib/api.js';

test('a method the server does not route is refused, not sent as a read', async () => {
  for (const method of ['PUT', 'DELETE', 'patch']) {
    await assert.rejects(api.pluginApp('shelf', method, 'prefs', null, { a: 1 }), /GET or POST/);
  }
});
