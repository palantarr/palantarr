// How the large controls' zoom reaches viewport units and frames
// (lib/zoom.js), which engines do differently: found by measuring, never by
// name. Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

import { applyLarge } from '../lib/large.js';
import { frameLook } from '../lib/frame-styles.js';
import { frameZoom, unitsZoomed } from '../lib/zoom.js';

const css = (file) => readFileSync(new URL(`../${file}`, import.meta.url), 'utf8');

// As measured with the root zoomed 1.6 in a window 1200 wide: what's 100vw
// wide, and what's as wide as the window; how wide a frame 100 wide says its
// own window is; and in it, itself zoomed 1.6, the first two again.
const ENGINES = {
  'Chromium 159': { page: [1200, 750], frame: 100, frameZoomed: null, units: true, frames: true },
  'WebKit 27': { page: [1200, 750], frame: 100, frameZoomed: null, units: true, frames: true },
  'WebKitGTK 2.50': { page: [750, 750], frame: 160, frameZoomed: [100, 100], units: false, frames: false },
};

/** A document that measures as an engine does; what's added to it is kept
 *  in `left` until it's removed. */
function doc({ page, frame, frameZoomed, on = true }, left = new Set()) {
  const root = { style: {}, classes: new Set() };
  root.classList = {
    toggle: (name, add) => { if (add) root.classes.add(name); else root.classes.delete(name); },
    contains: (name) => root.classes.has(name),
  };
  root.append = (...nodes) => nodes.forEach((n) => left.add(n));
  return {
    documentElement: root,
    defaultView: { getComputedStyle: () => ({ getPropertyValue: () => (on ? '1.6' : '1') }) },
    createElement: (tag) => {
      const node = { tag, style: {}, setAttribute() {}, remove: () => left.delete(node) };
      if (tag === 'iframe') {
        return Object.assign(node, { offsetWidth: 100, contentWindow: { innerWidth: frame }, contentDocument: doc({ page: frameZoomed }, left) });
      }
      Object.defineProperty(node, 'offsetWidth', { get: () => page[node.style.width === '100vw' ? 0 : 1] });
      return node;
    },
    left,
  };
}

for (const [engine, measured] of Object.entries(ENGINES)) {
  test(`viewport units and frames, as ${engine} has them`, () => {
    const d = doc(measured);
    assert.equal(unitsZoomed(d, 1.6), measured.units);
    const look = frameZoom(d, 1.6);
    if (measured.frames) assert.equal(look, '', 'the page\'s zoom is the frame\'s already');
    else assert.equal(look, `--zoom:1.6;--unit-zoom:${measured.units ? 1.6 : 1};zoom:1.6;`);
    assert.equal(d.left.size, 0, 'nothing measured with is left');
  });
}

test('not zoomed, nothing is measured and a frame is told nothing', () => {
  const d = { documentElement: null };
  assert.equal(unitsZoomed(d, 1), true);
  assert.equal(frameZoom(d, 1), '');
});

test('large controls are measured as they turn on, in the one go', () => {
  globalThis.localStorage = { getItem: () => null, setItem() {} };
  for (const [engine, measured] of Object.entries(ENGINES)) {
    globalThis.document = doc(measured);
    globalThis.window = globalThis.document.defaultView;
    applyLarge(true);
    const { classes } = document.documentElement;
    assert.deepEqual([classes.has('large'), classes.has('units-fit')], [true, !measured.units], engine);
    applyLarge(false);
    assert.equal(classes.has('large'), false, engine);
  }
});

test('what the viewport sizes is divided by --unit-zoom, never by --zoom', () => {
  const base = css('styles.css');
  assert.doesNotMatch(base, /\/ var\(--zoom\)/);
  assert.match(base, /:root\.units-fit \{ --unit-zoom: 1; \}/);
});

test("a frame's look has its zoom, after the look's own", () => {
  const style = { colorScheme: 'dark', getPropertyValue: () => '' };
  assert.match(frameLook(style, 'Inter', '--zoom:1.6;zoom:1.6;'), /^:root\{.*;--zoom:1\.6;zoom:1\.6;color-scheme:dark\}/);
  assert.doesNotMatch(frameLook(style, 'Inter'), /zoom/);
});
