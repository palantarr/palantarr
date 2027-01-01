// The Home a user sees: their layout or the default, and their own time
// range and refresh over it. Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

// The grid's module listens for frames' messages as it loads.
globalThis.addEventListener ??= () => {};
const { homeLayout, fromOneColumn } = await import('../lib/home.js');

const widget = (id) => ({ id, plugin: 'shelf', widget: id, x: 0, y: 0, w: 4, h: 2, parameters: {} });
const fallback = { version: 1, context: { time_range: '7d', refresh_secs: 0 }, widgets: [widget('a')] };

test('a time range of their own is kept apart from the default layout, which still comes through', () => {
  const mine = homeLayout({ own: null, fallback, context: { time_range: '30d' } }, []);
  assert.equal(mine.context.time_range, '30d');
  assert.deepEqual(mine.widgets.map((w) => w.id), ['a']);
  const later = { ...fallback, widgets: [widget('a'), widget('b')] };
  assert.deepEqual(homeLayout({ own: null, fallback: later, context: { time_range: '30d' } }, []).widgets.map((w) => w.id), ['a', 'b']);
});

test('their own layout wins over the default, and their context over the layout\'s', () => {
  const own = { version: 1, context: { time_range: '14d', refresh_secs: 60 }, widgets: [widget('c')] };
  const mine = homeLayout({ own, fallback, context: { time_range: '90d' } }, []);
  assert.deepEqual(mine.widgets.map((w) => w.id), ['c']);
  assert.deepEqual(mine.context, { time_range: '90d', refresh_secs: 60 });
  assert.deepEqual(homeLayout({ own, fallback, context: null }, []).context, { time_range: '14d', refresh_secs: 60 });
});

// Three across, then one below, as laid out wide.
const WIDE = [
  { id: 'a', x: 0, y: 0, w: 3, h: 2 }, { id: 'b', x: 3, y: 0, w: 3, h: 2 },
  { id: 'c', x: 6, y: 0, w: 6, h: 2 }, { id: 'd', x: 0, y: 2, w: 12, h: 4 },
];
const at = (widgets) => widgets.map(({ id, x, y, w, h }) => [id, x, y, w, h].join(' '));

test('arranged in one column, as on a phone, the wide layout is as it was', () => {
  const rows = [{ id: 'a', y: 0, h: 2 }, { id: 'b', y: 2, h: 2 }, { id: 'c', y: 4, h: 3 }, { id: 'd', y: 7, h: 4 }];
  assert.deepEqual(at(fromOneColumn(WIDE, rows)), ['a 0 0 3 2', 'b 3 0 3 2', 'c 6 0 6 3', 'd 0 2 12 4'],
    'only a height changed there is taken');
});

test('put in another order in one column, the widgets follow it wide, each its own width', () => {
  const rows = [{ id: 'd', y: 0, h: 4 }, { id: 'a', y: 4, h: 2 }, { id: 'b', y: 6, h: 2 }, { id: 'c', y: 8, h: 2 }];
  assert.deepEqual(at(fromOneColumn(WIDE, rows)), ['d 0 0 12 4', 'a 0 4 3 2', 'b 3 4 3 2', 'c 6 4 6 2']);
});
