// What a framed plugin screen is written with to look like the app: run
// with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { frameRoot, frameStyles } from '../lib/frame-styles.js';

const sheet = (href, ...rules) => ({ href, cssRules: rules.map((cssText) => ({ cssText })) });

test('a frame gets the app look, and nothing else the page loaded', () => {
  const css = frameStyles([
    sheet('https://app.example/styles.css', '.btn { padding: 8px; }'),
    sheet('https://app.example/vendor/gridstack/gridstack.min.css', '.grid-stack { position: relative; }'),
    sheet('https://app.example/linear.css', '.group-head { display: flex; }'),
    sheet(null, '.inline { color: red; }'),
  ]);
  assert.match(css, /\.btn \{ padding: 8px; \}/);
  assert.match(css, /\.group-head \{ display: flex; \}/);
  assert.doesNotMatch(css, /grid-stack|\.inline/);
  // The look before the reset of the shell's page layout, which comes last.
  assert.ok(css.indexOf('.group-head') < css.lastIndexOf('body'));
  assert.match(css.slice(css.lastIndexOf('body')), /display:\s*flow-root/);
});

test('a sheet that can\'t be read is passed over, not fatal', () => {
  const unreadable = { href: 'https://app.example/linear.css', get cssRules() { throw new Error('blocked'); } };
  assert.doesNotThrow(() => frameStyles([unreadable]));
});

test("a frame takes the page's colour scheme, so the browser paints nothing behind it", () => {
  const css = frameRoot('--fg-primary:#fff', 'dark', 'Inter');
  assert.match(css, /color-scheme:dark[;}]/);
  assert.match(css, /background:transparent/);
  assert.match(frameRoot('', '', 'Inter'), /color-scheme:normal[;}]/);
});

test("a frame's look is the page's tokens and scheme as they are now, each token once", async () => {
  const { frameLook } = await import('../lib/frame-styles.js');
  const page = (values, colorScheme) => ({ colorScheme, getPropertyValue: (t) => values[t] || '' });
  const dark = frameLook(page({ '--fg-primary': ' #eee ', '--bg-surface': '#111' }, 'dark'), 'Inter');
  assert.match(dark, /--fg-primary:#eee;/);
  assert.match(dark, /color-scheme:dark[;}]/);
  assert.equal(dark.match(/--bg-canvas:/g).length, 1);
  const light = frameLook(page({ '--fg-primary': '#111' }, 'light'), 'Inter');
  assert.match(light, /--fg-primary:#111;/);
  assert.match(light, /color-scheme:light[;}]/);
});

test("a frame's body holds its last child's margin: what's past the height it reports would scroll", () => {
  assert.match(frameStyles([]), /body\{display:flow-root;/);
});
