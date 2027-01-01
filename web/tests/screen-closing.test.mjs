// A screen being closed finishes first (lib/el.js screenClosing): what its
// `palantarr:closing` listeners hand to waitUntil is waited for, and one
// resolving to false holds the close. Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { CLOSING_EVENT, screenClosing } from '../lib/el.js';

test('a screen with nothing to finish lets go at once', async () => {
  assert.equal(await screenClosing(new EventTarget()), true);
  assert.equal(await screenClosing(null), true);
});

test("a screen's work is waited for before it lets go", async () => {
  const screen = new EventTarget();
  let saved = false;
  screen.addEventListener(CLOSING_EVENT, (e) => {
    e.detail.waitUntil(new Promise((r) => setTimeout(() => { saved = true; r(); }, 10)));
  });
  assert.equal(await screenClosing(screen), true);
  assert.equal(saved, true);
});

test('a screen that could not finish holds the close; one that threw lets go', async () => {
  const holding = new EventTarget();
  holding.addEventListener(CLOSING_EVENT, (e) => { e.detail.waitUntil(Promise.resolve(true)); e.detail.waitUntil(Promise.resolve(false)); });
  assert.equal(await screenClosing(holding), false);
  const threw = new EventTarget();
  threw.addEventListener(CLOSING_EVENT, (e) => e.detail.waitUntil(Promise.reject(new Error('no'))));
  assert.equal(await screenClosing(threw), true);
});
