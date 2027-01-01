// The Discover screen against a fake host and a minimal DOM: what it says
// when a read fails. Run with `node --test plugins/activity/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { shown } from './screens.mjs';

const LISTS = { lists: [{ id: 'trending', label: 'Trending', items: [{ id: 'd1', media_type: 'movie', title: 'Dune', plugin: 'films' }] }], failures: [] };

test("media types that can't be read are said so, the lists still shown", async (t) => {
  const told = [];
  t.mock.method(console, 'error', (...args) => told.push(args.join(' ')));
  const view = await shown('palantarr-discover', { call: async () => LISTS, mediaTypes: async () => { throw new Error('offline'); } });
  assert.match(view.textContent, /Couldn't load the media types' names: offline/);
  assert.match(view.textContent, /Dune/);
  assert.equal(told.length, 1);
});

test('media types that can be read name the lists\' items', async () => {
  const view = await shown('palantarr-discover', { call: async () => LISTS });
  assert.match(view.textContent, /Films/);
  assert.doesNotMatch(view.textContent, /Couldn't/);
});

test('a title not held is opened from its card, to be asked for there', async () => {
  const opened = [];
  const view = await shown('palantarr-discover', { call: async () => LISTS, showItem: (item) => opened.push(item) });
  const find = (n) => (n.attrs?.text === 'Request / Find' ? n : (n.children || []).map(find).find(Boolean));
  find(view).attrs.onclick();
  assert.deepEqual(opened, LISTS.lists[0].items);
});
