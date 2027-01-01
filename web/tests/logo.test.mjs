// The blinking logo, inlined so the app can start a blink: run with
// `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

import { blinkOnDemand, scopeIds } from '../lib/logo.js';

const svg = readFileSync(new URL('../assets/logo-blink.svg', import.meta.url), 'utf8');
const animates = (s) => s.match(/<animate\b[^>]*>/g) || [];
const attr = (tag, name) => (tag.match(new RegExp(`\\b${name}="([^"]*)"`)) || [])[1];

test('the shipped logo blinks on a loop, which the app turns into one blink it starts', () => {
  const looping = animates(svg);
  assert.ok(looping.length > 0, 'the logo has its lids animated');
  const once = animates(blinkOnDemand(svg));
  assert.equal(once.length, looping.length);
  once.forEach((a, i) => {
    const before = attr(looping[i], 'values').split(';');
    assert.equal(attr(a, 'begin'), 'indefinite', 'starts only when the app says');
    assert.equal(attr(a, 'repeatCount'), '1');
    assert.equal(attr(a, 'keyTimes'), '0;0.5;1');
    // Open, shut, open: the blink itself, not the long wait before it.
    assert.deepEqual(attr(a, 'values').split(';'), before.slice(-3));
    assert.equal(attr(a, 'keySplines').split(';').length, 2);
    assert.ok(parseFloat(attr(a, 'dur')) < 1, 'a blink, not the loop');
  });
});

test("an inlined logo's ids are its own, and so are its references", () => {
  const scoped = scopeIds(svg, 'brand-');
  const ids = [...scoped.matchAll(/\bid="([^"]+)"/g)].map((m) => m[1]);
  assert.ok(ids.length > 0);
  assert.ok(ids.every((id) => id.startsWith('brand-')), ids.join(','));
  const refs = [...scoped.matchAll(/url\(#([^)]+)\)|href="#([^"]+)"/g)].map((m) => m[1] || m[2]);
  assert.ok(refs.length > 0);
  assert.ok(refs.every((r) => ids.includes(r)), `dangling: ${refs.filter((r) => !ids.includes(r))}`);
});
