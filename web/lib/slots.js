// The shell slots a screen places itself (host.slot), drawn: an item's
// (item.*), narrowed to its item, and a tag's (tag.*), whose context is the
// tag and whose scope is the screen's. A row's actions and a tag's sit
// inline; the rest are blocks.

import { viewerItemId } from './viewers.js';

/** The slots a screen may place. */
export const SLOT_IDS = new Set([
  'home.widget', 'settings.section', 'item.panel', 'item.action', 'item.row_action', 'tag.action', 'plugins.badge', 'doctor.panel',
]);

const INLINE = new Set(['item.row_action', 'tag.action']);

/** What fill `f` of an item.* slot is told of item `i`: `base`, the item's own
 *  context, of its plugin's copy where that plugin is one of several that have
 *  the title. */
export function contextOf(f, i, base) {
  const own = viewerItemId(i, f);
  return own == null ? base : { ...base, plugin: f.plugin, item_id: own };
}

/** Slot `id`'s fills of `scope`, drawn for `context` (an item.* slot's item,
 *  or a tag.* slot's `{ prefix, value }`), each passed it as its context:
 *  `inline(f, within, context)` and `block(...)` draw one, `el` the
 *  wrapper. Null for a slot no screen places. */
export function drawSlot(id, context, scope, { el, inline, block }) {
  if (!SLOT_IDS.has(id)) return null;
  const within = context && id.startsWith('item.') ? scope.forItem(context) : scope;
  const fills = within.fills(id);
  if (INLINE.has(id)) {
    return el('span', { class: 'fill-slot' }, fills.map((f) => el('span', { class: 'fill-row-action' }, inline(f, within, context))));
  }
  return el('div', { class: 'fill-slot' }, fills.map((f) => block(f, within, context)).filter(Boolean));
}
