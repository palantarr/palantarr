// The miniplayer's place: a corner by default, always within the window,
// never smaller than it can be used at, and not floated on a narrow screen.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { MINI_MARGIN, MINI_MIN, canFloat, miniDefault, miniFit } from '../lib/miniplayer.js';

const view = { w: 1920, h: 1080 };
const within = (r, v) => r.x >= MINI_MARGIN && r.y >= MINI_MARGIN
  && r.x + r.w <= v.w - MINI_MARGIN && r.y + r.h <= v.h - MINI_MARGIN;

test('it starts in the bottom-right corner, 16:9 below its head', () => {
  const r = miniDefault(view, 44);
  assert.equal(r.x + r.w, view.w - MINI_MARGIN);
  assert.equal(r.y + r.h, view.h - MINI_MARGIN);
  assert.equal(r.h - 44, Math.round((r.w * 9) / 16));
  assert.ok(within(r, view));
});

test('a place kept from a bigger window is brought back inside this one', () => {
  const small = { w: 800, h: 600 };
  for (const kept of [
    { x: 1500, y: 900, w: 480, h: 314 },
    { x: -200, y: -50, w: 480, h: 314 },
    { x: 10, y: 10, w: 3000, h: 2000 },
  ]) {
    assert.ok(within(miniFit(kept, small), small), JSON.stringify(kept));
  }
});

test('it is never resized below a usable size', () => {
  const r = miniFit({ x: 100, y: 100, w: 20, h: 10 }, view);
  assert.equal(r.w, MINI_MIN.w);
  assert.equal(r.h, MINI_MIN.h);
});

test('a place that fits is kept as it is', () => {
  const r = { x: 300, y: 200, w: 640, h: 404 };
  assert.deepEqual(miniFit(r, view), r);
});

test('a narrow screen has no room to float in', () => {
  assert.equal(canFloat(view), true);
  assert.equal(canFloat({ w: 600, h: 900 }), false);
});

test('anything that is not a place is the default', () => {
  for (const junk of [null, undefined, {}, { x: 'a', y: 1, w: 2, h: 3 }]) {
    assert.deepEqual(miniFit(junk, view, 44), miniDefault(view, 44));
  }
});
