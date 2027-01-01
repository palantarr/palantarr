// Your settings' "Ways to open": per media type, and per kind of item one
// was chosen for, the order this device
// tries the viewers in (lib/viewers.js), moved up and down, saved as it's
// changed.

import { el, readOr, toast } from './dom.js';
import { notSaved } from './failures.js';
import { cache, mySettings, pluginName, updateMySettings } from '../app.js';
import { contentTypeMatches, deviceId, inOrder, moveViewer, orderedKinds, setViewerOrder, viewerKey, viewerOf, viewerOrder, viewersForType } from './viewers.js';

/** One media type's (or kind's) list: `offered` in this device's order, and any it
 *  names that's offered no more (removable). */
function typeOrder(type, offered, device, settings) {
  const list = el('ol', { class: 'rows viewer-order' });
  const box = el('div', { class: 'field' }, [el('span', { class: 'muted' }, type.name), list]);
  let order = viewerOrder(settings, device, type.id);
  const save = async (keys) => {
    try {
      const s = await updateMySettings((s) => { setViewerOrder(s, device, type.id, keys); });
      order = viewerOrder(s, device, type.id);
      draw();
    } catch (e) { toast(notSaved(e), true); }
  };
  const draw = () => {
    const shown = inOrder(offered, order);
    const keys = shown.map(viewerKey);
    const gone = order.filter((k) => !keys.includes(viewerOf(k)));
    const button = (label, aria, disabled, onclick) =>
      el('button', { class: 'btn btn-xs', type: 'button', 'aria-label': aria, disabled: disabled ? '' : null, onclick }, label);
    list.replaceChildren(
      ...shown.map((v, idx) => el('li', { class: 'row static tight' }, [
        el('span', { class: 'row-title text-sm' }, v.label || v.id),
        el('span', { class: 'row-sub text-xs' }, pluginName(v.plugin)),
        el('span', { class: 'row-meta' }, [
          button('↑', `Try ${v.label} earlier`, idx === 0, () => save(moveViewer(keys, viewerKey(v), -1))),
          button('↓', `Try ${v.label} later`, idx === shown.length - 1, () => save(moveViewer(keys, viewerKey(v), 1))),
        ]),
      ])),
      ...gone.map((k) => el('li', { class: 'row static tight' }, [
        el('span', { class: 'row-title text-sm muted' }, k),
        el('span', { class: 'row-sub text-xs' }, 'not offered here now'),
        el('span', { class: 'row-meta' }, button('Remove', `Remove ${k}`, false, () => save(order.filter((o) => o !== k)))),
      ])),
    );
    reset.hidden = !order.length;
  };
  const reset = el('button', { class: 'btn btn-xs mt-6', type: 'button', onclick: () => save([]) }, 'Reset to the default order');
  box.appendChild(reset);
  draw();
  return box;
}

/** The "Ways to open" card (`card(title, ...kids)`), for the media types
 *  with more than one viewer, or an order kept; none, null. */
export function viewerOrderCard(card) {
  const viewers = (cache.contributions && cache.contributions.viewers) || [];
  const device = deviceId();
  const body = el('div', {}, el('div', { class: 'muted text-sm' }, 'Loading…'));
  const types = cache.mediaTypes.map((t) => [t, viewersForType(viewers, cache.plugins, t.id)]);
  if (!types.some(([, offered]) => offered.length > 1)) return null;
  readOr('your settings', mySettings(), {}).then((settings) => {
    const lists = types
      .filter(([t, offered]) => offered.length > 1 || viewerOrder(settings, device, t.id).length)
      .map(([t, offered]) => typeOrder(t, offered, device, settings));
    const kinds = orderedKinds(settings, device, cache.mediaTypes.map((t) => t.id))
      .map((kind) => typeOrder({ id: kind, name: `Only ${kind}` },
        viewers.filter((v) => (v.accepts || []).some((a) => contentTypeMatches(kind, a))), device, settings));
    body.replaceChildren(
      el('p', { class: 'muted' }, 'Opening an item tries these in order, on this device: one that says it can\'t (and why) is skipped for the next.'),
      ...lists,
      ...kinds,
    );
  });
  return card('Ways to open', body);
}
