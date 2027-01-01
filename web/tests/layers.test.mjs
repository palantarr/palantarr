// What opens over what: a screen in a viewer asks through the app's own
// dialogs, menus and toasts, which are of no use under it.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

import { VIEWER_LAYER } from '../lib/over.js';

const css = readFileSync(new URL('../styles.css', import.meta.url), 'utf8')
  + readFileSync(new URL('../linear.css', import.meta.url), 'utf8');

/** The z-index of the rule for `selector` alone. */
const layer = (selector) => {
  const rule = css.match(new RegExp(`^\\${selector} \\{([^}]*z-index[^}]*)\\}`, 'm'));
  assert.ok(rule, `${selector} has a layer`);
  return Number(rule[1].match(/z-index:\s*(\d+)/)[1]);
};

test('a viewer is over the page, and under a dialog, the palette and a toast', () => {
  const viewer = layer('.viewer-overlay');
  assert.equal(viewer, VIEWER_LAYER);
  for (const under of ['.dt-choice-panel', '.update-banner', '.large-offer']) assert.ok(layer(under) < viewer, under);
  for (const over of ['.dc-overlay', '.palette-overlay', '.app-menu', '.waiting-bar', '.not-opened-over', '.toast']) assert.ok(layer(over) > viewer, over);
});
