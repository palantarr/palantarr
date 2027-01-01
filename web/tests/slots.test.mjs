// A shell slot a screen places (host.slot): which fills it draws, with what
// context, inline or as blocks. Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { makeScope } from '../lib/scope.js';
import { contextOf, drawSlot } from '../lib/slots.js';

const fills = [
  { plugin: 'asks', id: 'follow-tag', slot: 'tag.action' },
  { plugin: 'asks', id: 'row', slot: 'item.row_action', media_types: ['movie'] },
  { plugin: 'asks', id: 'panel', slot: 'item.panel', media_types: ['movie'] },
];

/** The drawing, as plain objects: each fill drawn kept with its scope and context. */
function drawer() {
  const drawn = [];
  const el = (tag, attrs, children) => ({ tag, attrs, children });
  const draw = (f, within, context) => { drawn.push({ id: f.id, within, context }); return { fill: f.id }; };
  return { drawn, draw: { el, inline: draw, block: draw } };
}

test('a tag.action fill is drawn inline with its tag as the context', () => {
  const { drawn, draw } = drawer();
  const scope = makeScope(fills);
  const tag = { prefix: 'director', value: 'Ada Vance' };
  const slot = drawSlot('tag.action', tag, scope, draw);
  assert.equal(slot.tag, 'span');
  assert.deepEqual(slot.children.map((c) => [c.tag, c.attrs.class]), [['span', 'fill-row-action']]);
  assert.deepEqual(drawn.map((d) => d.id), ['follow-tag']);
  assert.equal(drawn[0].context, tag);
  assert.equal(drawn[0].within, scope, 'a tag is no item: the scope is not narrowed to one');
});

test("a tag's fills are drawn in a typed screen's scope too", () => {
  const { drawn, draw } = drawer();
  drawSlot('tag.action', { prefix: 'genre', value: 'horror' }, makeScope(fills).narrow(['book']), draw);
  assert.deepEqual(drawn.map((d) => d.id), ['follow-tag']);
});

test("an item's slot is narrowed to its item; a row's actions are inline, a panel's blocks", () => {
  const { drawn, draw } = drawer();
  const item = { plugin: 'films', media_type: 'movie', item_id: '1' };
  const row = drawSlot('item.row_action', item, makeScope(fills), draw);
  const panel = drawSlot('item.panel', item, makeScope(fills), draw);
  assert.equal(row.tag, 'span');
  assert.equal(panel.tag, 'div');
  assert.deepEqual(drawn.map((d) => [d.id, d.within.mediaType, d.context]), [['row', 'movie', item], ['panel', 'movie', item]]);
});

test('a slot that is no shell slot draws nothing', () => {
  const { draw } = drawer();
  assert.equal(drawSlot('tag.unknown', {}, makeScope(fills), draw), null);
});

// One title from several plugins, merged: whichever copy is the item's own,
// each plugin's fills are told of their plugin's copy of it, by its id there.
const held = (mediaType, ...copies) => ({
  plugin: copies[0][0], id: copies[0][1], media_type: mediaType,
  sources: copies.map(([plugin, id]) => ({ plugin, item_id: id })),
});
const base = (i) => ({ plugin: i.plugin, media_type: i.media_type, item_id: i.id, title: 'A title' });

for (const mediaType of ['movie', 'comic', 'game']) {
  test(`a ${mediaType} kept by a manager and a server is the manager's to the manager's fills, whichever is first`, () => {
    const copies = [['server', 'srv-9'], ['manager', '42']];
    for (const order of [copies, [...copies].reverse()]) {
      const item = held(mediaType, ...order);
      for (const [plugin, id] of copies) {
        assert.deepEqual(contextOf({ plugin }, item, base(item)), { ...base(item), plugin, item_id: id });
      }
    }
  });
}

test("a fill of a plugin that hasn't the title is told of the title's own copy", () => {
  const item = held('movie', ['server', 'srv-9'], ['manager', '42']);
  assert.deepEqual(contextOf({ plugin: 'asks' }, item, base(item)), base(item));
  const single = { plugin: 'manager', id: '42', media_type: 'movie' };
  assert.deepEqual(contextOf({ plugin: 'asks' }, single, base(single)), base(single));
  assert.deepEqual(contextOf({ plugin: 'manager' }, single, base(single)), base(single));
});
