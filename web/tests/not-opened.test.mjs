// A link the app's window couldn't open in a browser, said on the page with
// its address (lib/not-opened.js). Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { NOT_OPENED, watchNotOpened } from '../lib/not-opened.js';

test('a link nothing opened is shown, its address whole; anything else is not', () => {
  const page = new EventTarget();
  const shown = [];
  watchNotOpened(page, (url) => shown.push(url));
  for (const detail of ['https://login.example.com/device?code=AB-CD', 'javascript:alert(1)', null]) {
    page.dispatchEvent(new CustomEvent(NOT_OPENED, { detail }));
  }
  assert.deepEqual(shown, ['https://login.example.com/device?code=AB-CD']);
});
