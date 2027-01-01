// Whatever a user keeps on a title is there whichever plugin's copy of it is
// the one shown: which that is changes as plugins come and go. Each place the
// shell matches a kept thing to an item is held to it here; the server's own
// are in crates/server/tests/shelves.rs. Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { sameTitle } from '../lib/el.js';
import { isKept, keptCopy } from '../lib/keep.js';
import { libraryPage } from '../lib/library-page.js';
import { contextOf } from '../lib/slots.js';
import { syncNow } from '../lib/sync.js';

const COPIES = [{ plugin: 'films', id: '1' }, { plugin: 'player', id: 'a9' }];

/** The title, its copy `n` shown: the others are its sources. */
const shown = (n) => {
  const { plugin, id } = COPIES[n];
  return {
    plugin, id, media_type: 'film', title: 'Alpha', external_ids: { ref: 'alpha' },
    sources: COPIES.map((c) => ({ plugin: c.plugin, item_id: c.id })).filter((c) => c.plugin !== plugin),
  };
};
const other = { plugin: 'player', id: '1', media_type: 'film', title: 'Beta', external_ids: { ref: 'beta' } };
const kept = ({ plugin, id }, over = {}) => ({ plugin, media_type: 'film', item_id: id, ...over });

/** What a user keeps on the copy `on`, each with whether `item` has it. */
const KEPT = {
  'what a plugin keeps': (on, item) => sameTitle(item, kept(on)),
  "what a plugin keeps, told of the item by its fill's context": (on, item) => sameTitle(contextOf({ plugin: 'asks' }, item, { plugin: item.plugin, item_id: item.id, media_type: item.media_type, sources: item.sources }), kept(on)),
  'a copy kept offline': (on, item) => isKept({ items: [kept(on, { kept_at: '2026-12-01T00:00:00Z', missing: [] })] }, item),
  'a place on a shelf': (on, item) => libraryPage({ items: [item], fields: [], places: [kept(on, { position: 0.5, last_at: '2026-12-01T00:00:00Z' })] }, { shelf: 'in_progress' }).rows.length === 1,
  'a place that gave way to a later one': async (on, item) => {
    const status = async () => ({ following: 'https://server.example', passed_places: [{ plugin: on.plugin, left: kept(on, { position: 0.8 }), stands: { position: 0.5 } }] });
    return /opens at 50%/.test(await syncNow(() => {}, { status, now: status, of: item }) || '');
  },
};

for (const [what, has] of Object.entries(KEPT)) {
  test(`${what} is there whichever copy of its title is shown`, async () => {
    for (const on of COPIES) {
      for (const n of [0, 1]) assert.equal(await has(on, shown(n)), true, `kept on ${on.plugin}'s, ${COPIES[n].plugin}'s shown`);
      assert.equal(await has(on, other), false, `kept on ${on.plugin}'s, another title shown`);
    }
  });
}

test("a title kept by a copy no longer here is known by an id they share, compared as the server's merge does", () => {
  const gone = kept({ plugin: 'catalogue', id: '77' }, { external_ids: { ' REF ': 'alpha ' } });
  assert.equal(sameTitle(shown(0), gone), true);
  assert.equal(sameTitle(other, gone), false);
  assert.equal(sameTitle({ ...shown(0), media_type: 'book' }, gone), false, 'an id is of its media type');
  assert.equal(sameTitle({ plugin: 'x', id: '1' }, { plugin: 'y', item_id: '1', external_ids: { ref: '' } }), false);
});

test('a title kept offline by one copy is opened by that copy', () => {
  const list = { items: [kept(COPIES[1], { kept_at: '2026-12-01T00:00:00Z', missing: [] })] };
  assert.deepEqual([keptCopy(list, shown(0)).plugin, keptCopy(list, shown(0)).item_id], ['player', 'a9']);
  assert.equal(keptCopy(list, other), null);
});
