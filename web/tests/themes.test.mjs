// Which plugins' themes the app offers and applies: run with
// `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { shellStyles, themes } from '../lib/themes.js';

const fill = (plugin, id, slot = 'shell.theme') => ({ slot, plugin, id, label: id, content: { kind: 'stylesheet', stylesheet: `${id}.css` } });

test("a theme's CSS runs on the app's origin, so only plugins trusted in-app may give one", () => {
  const fills = [fill('trusted', 'nord'), fill('framed', 'phish'), { slot: 'home.widget', plugin: 'trusted', id: 'w', content: {} }];
  assert.deepEqual(themes(fills, ['trusted']).map((f) => `${f.plugin}:${f.id}`), ['trusted:nord']);
  assert.deepEqual(themes(fills, []), []);
});

test('always-on shell.style fills follow the same in-app trust boundary', () => {
  const fills = [fill('trusted', 'style', 'shell.style'), fill('framed', 'style', 'shell.style'), fill('trusted', 'nord', 'shell.theme')];
  assert.deepEqual(shellStyles(fills, ['trusted']).map((f) => `${f.plugin}:${f.id}`), ['trusted:style']);
  assert.deepEqual(shellStyles(fills, []), []);
});
