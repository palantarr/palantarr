// Matching contributed media viewers against an item's asset content types,
// and the order they're tried in: the user's, per media type and device,
// kept in their settings (`viewer_order[device][media_type]`, viewer keys).
// Opening tries them in it, skipping one whose own check says it can't.

import { browserStore } from './api.js';
import { randomHex } from './random.js';

const VERB_LABELS = { read: 'Read', play: 'Play', launch: 'Launch' };

/** Human label for a viewer verb (`read` -> `Read`, `play` -> `Play`, `launch` -> `Launch`). */
export function verbLabel(verb) {
  const k = String(verb || '').toLowerCase();
  return VERB_LABELS[k] || 'Open';
}

/** Stable identifier for a contributed viewer (`"<plugin>:<id>"`), and for
 *  one of a title's copies to open in it (`"<plugin>:<id>@<source's plugin>"`). */
export function viewerKey(v) {
  return `${v.plugin}:${v.id}${v.source ? `@${v.source.plugin}` : ''}`;
}

/** The viewer `key` is of, whichever copy it names. */
export const viewerOf = (key) => key.split('@')[0];

/** What a viewer opening item `i` is told of it: `base`, the item's own
 *  context, of the copy opened (`copy`, one of its sources) where there's one. */
export function viewerContext(i, copy, base) {
  return {
    ...base,
    ...(copy ? { plugin: copy.plugin, item_id: copy.item_id } : {}),
    subtitle: i.subtitle || undefined,
    overview: i.overview || undefined,
    fields: i.fields && Object.keys(i.fields).length ? i.fields : undefined,
    parts: Array.isArray(i.parts) && i.parts.length ? i.parts : undefined,
    files: Array.isArray(i.files) && i.files.length ? i.files : undefined,
    // What the viewer was picked by: this copy's, else the item's.
    asset_types: (copy && copy.asset_types && copy.asset_types.length ? copy : i).asset_types || undefined,
  };
}

/** Whether opaque content type `type` matches pattern `pattern` (exact or `major/*`, ASCII case-insensitive). */
export function contentTypeMatches(type, pattern) {
  const t = String(type || '').trim().toLowerCase();
  const p = String(pattern || '').trim().toLowerCase();
  if (!t || !p) return false;
  if (p === '*' || p === '*/*' || p === t) return true;
  if (p.endsWith('/*')) {
    const prefix = p.slice(0, -1); // includes trailing '/'
    return t.startsWith(prefix);
  }
  return false;
}

/** Returns all contributed viewers whose `accepts` match at least one of
 *  `item.asset_types`. A link viewer only when its own plugin has the item:
 *  one taking any type (`*\/*`) opens every item its plugin has, typed or not. */
export function matchingViewers(item, viewers) {
  const types = Array.isArray(item && item.asset_types) ? item.asset_types.filter(Boolean) : [];
  if (!Array.isArray(viewers) || !viewers.length) return [];
  return viewers.filter((v) => {
    const accepts = Array.isArray(v && v.accepts) ? v.accepts : [];
    if (v && v.open && v.open.kind === 'link') {
      if (viewerItemId(item, v) == null) return false;
      if (accepts.some((pat) => pat === '*/*' || pat === '*')) return true;
    }
    return accepts.some((pat) => types.some((t) => contentTypeMatches(t, pat)));
  });
}

/** The ways to open `item`: its matching viewers, a component or session
 *  viewer once for each copy (`source`) on hand that it can open, when another plugin
 *  than the item's own has one. */
export function waysToOpen(item, viewers) {
  const copies = (Array.isArray(item && item.sources) ? item.sources : []).filter((s) => s && s.available);
  return matchingViewers(item, viewers).flatMap((v) => {
    if (!v.open || !['component', 'session'].includes(v.open.kind)) return [v];
    const opens = copies.filter((s) => (s.asset_types || []).some((t) => (v.accepts || []).some((pat) => contentTypeMatches(t, pat))));
    const own = opens.length === 1 && opens[0].plugin === item.plugin;
    return opens.length && !own ? opens.map((source) => ({ ...v, source })) : [v];
  });
}

/** The id `viewer`'s own plugin has `item` by (the item's, or a source's),
 *  or null when it hasn't the item. */
export function viewerItemId(item, viewer) {
  if (!item || !viewer) return null;
  if (item.plugin === viewer.plugin) return item.id;
  const src = (Array.isArray(item.sources) ? item.sources : []).find((s) => s && s.plugin === viewer.plugin);
  return src ? src.item_id || item.id : null;
}

/** Where this device's id is kept: the browser's (or app's) storage, for
 *  every user of it. */
const DEVICE_KEY = 'palantarr.device';

/** This device's id: a random one made once (by `make`) and kept in
 *  `store`. Storage that's blocked gets one for this page only. */
export function deviceId(store = browserStore(), make = () => randomHex(16)) {
  try {
    const kept = store.getItem(DEVICE_KEY);
    if (kept) return kept;
    const made = make();
    store.setItem(DEVICE_KEY, made);
    return made;
  } catch { // told: storage blocked, so one for this visit
    return make();
  }
}

/** The viewer keys the user put first for `mediaType` on `device`, in
 *  order, from their `settings`; none, an empty list. */
export function viewerOrder(settings, device, mediaType) {
  const order = settings && settings.viewer_order && settings.viewer_order[device] && settings.viewer_order[device][mediaType];
  return Array.isArray(order) ? order.filter((k) => typeof k === 'string') : [];
}

/** Sets that order in `settings` (in place); an empty one is removed. */
export function setViewerOrder(settings, device, mediaType, keys) {
  const all = settings.viewer_order && typeof settings.viewer_order === 'object' ? settings.viewer_order : {};
  const mine = { ...(all[device] || {}) };
  if (keys.length) mine[mediaType] = [...keys];
  else delete mine[mediaType];
  if (Object.keys(mine).length) all[device] = mine;
  else delete all[device];
  if (Object.keys(all).length) settings.viewer_order = all;
  else delete settings.viewer_order;
  return settings;
}

/** What `item`'s own order is kept by: the first of its types, by name, that
 *  one of `viewers` names; none, its media type. The same whichever viewer
 *  is chosen, so that one choice replaces another. */
export function orderKind(item, viewers) {
  const named = new Set(viewers.flatMap((v) => v.accepts || []).filter((a) => !a.includes('*')).map((a) => a.toLowerCase()));
  const types = (item.asset_types || []).map((t) => String(t).toLowerCase()).filter((t) => named.has(t));
  return types.sort()[0] || item.media_type;
}

/** The order the user keeps on `device` for `item`'s kind, else for its
 *  media type. */
export function orderFor(settings, device, item, viewers) {
  const own = viewerOrder(settings, device, orderKind(item, viewers));
  return own.length ? own : viewerOrder(settings, device, item.media_type);
}

/** The kinds this device keeps an order for that aren't of `mediaTypes`. */
export function orderedKinds(settings, device, mediaTypes) {
  const mine = (settings && settings.viewer_order && settings.viewer_order[device]) || {};
  return Object.keys(mine).filter((k) => !mediaTypes.includes(k) && viewerOrder(settings, device, k).length).sort();
}

const FITS = ['well', 'partly', 'untried'];

/** How well `viewer` opens one of `types`, as its plugin says
 *  (`{ is, why }`): the best of those it accepts; null, it doesn't say. */
export function fitOf(viewer, types) {
  const fits = Object.entries(viewer.fits || {})
    .filter(([of]) => (types || []).some((t) => contentTypeMatches(t, of)))
    .map(([, fit]) => ({ is: FITS.includes(fit.is) ? fit.is : 'untried', why: fit.why || '' }));
  return fits.sort((a, b) => FITS.indexOf(a.is) - FITS.indexOf(b.is))[0] || null;
}

/** `viewers` in `order` (keys): those it names first, as it has them, then
 *  the rest, the best at opening one of `types` first, else as they came. A copy it doesn't name goes where its viewer
 *  does, and a viewer by itself where any of its copies does. */
export function inOrder(viewers, order, types = []) {
  const rank = (v) => {
    const key = viewerKey(v);
    const named = order.indexOf(key);
    const at = named >= 0 ? named : order.findIndex((k) => (v.source ? k === viewerOf(key) : viewerOf(k) === key));
    return at >= 0 ? at : order.length;
  };
  const fit = (v) => FITS.indexOf((fitOf(v, v.source ? v.source.asset_types : types) || { is: 'untried' }).is);
  return viewers.map((v, i) => [v, i])
    .sort(([a, i], [b, j]) => rank(a) - rank(b) || fit(a) - fit(b) || i - j)
    .map(([v]) => v);
}

/** `keys` with `key` moved `by` places (-1 up, 1 down), within the list. */
export function moveViewer(keys, key, by) {
  const from = keys.indexOf(key);
  const to = from + by;
  if (from < 0 || to < 0 || to >= keys.length) return [...keys];
  const out = [...keys];
  out.splice(to, 0, ...out.splice(from, 1));
  return out;
}

/** The viewers that may open items of `mediaType`: those of plugins (as
 *  `plugins` lists them) declaring it, or declaring none. */
export function viewersForType(viewers, plugins, mediaType) {
  return (viewers || []).filter((v) => {
    const own = ((plugins || []).find((p) => p.id === v.plugin) || {}).media_types || [];
    return !own.length || own.some((t) => t.id === mediaType);
  });
}

/** Opens the first of `viewers` (in order) that's available. One that
 *  declares a `check`, or has `threads`, is asked first (`available(v)`:
 *  `{ available, missing }`); one that says it can't, or whose asking or `open(v)` fails,
 *  is skipped, told to `skipped(v, missing)`, and the next tried. Answers
 *  `{ opened, skipped: [{ viewer, missing }] }`; `opened` null when none
 *  could. */
export async function openInOrder(viewers, { available, open, skipped = () => {} }) {
  const passed = [];
  const skip = (viewer, missing) => {
    passed.push({ viewer, missing });
    skipped(viewer, missing);
  };
  for (const v of viewers) {
    if (v.check || v.threads) {
      let answer;
      try {
        answer = await available(v);
      } catch (e) {
        skip(v, (e && e.message) || String(e));
        continue;
      }
      if (!answer || answer.available === false) {
        skip(v, (answer && answer.missing) || 'unavailable, and it said no more');
        continue;
      }
    }
    try {
      await open(v);
      return { opened: v, skipped: passed };
    } catch (e) {
      skip(v, (e && e.message) || String(e));
    }
  }
  return { opened: null, skipped: passed };
}
