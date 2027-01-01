// An item in the inspector: its picture, fields, files and downloads, and
// what plugins add to it (the item.* slots).

import { api, downloadBundleUrl, downloadFileUrl, isDemo, openExternal, triggerDownload, webLink } from './api.js';
import { bytes, el, failed, fieldText, imageSrc, picture, provenance, readOr, toast, typeColour } from './dom.js';
import { notSaved } from './failures.js';
import { icon } from './icons.js';
import {
  appScope, cache, can, canAt, drawFill, drawSlot, hostSide, mine, mySettings, openInspector, pluginName, props, typeName, updateMySettings,
} from '../app.js';
import { typeIconSrc } from './nav.js';
import { offersFor } from './offers.js';
import { approveFiles } from './program-grant.js';
import { keptButNotOpened, runHere, runsOn } from './followed.js';
import { createHost } from './host.js';
import { OWN, ownTags, tagLink } from './item-tags.js';
import { threadsMissing } from './threads.js';
import { openViewerOverlay } from './viewer-overlay.js';
import { downloadFrom } from './media-address.js';
import { sessionHost } from './sessions.js';
import { contextOf } from './slots.js';
import { syncNow } from './sync.js';
import { keepControl, keptCopy } from './keep.js';
import {
  deviceId, fitOf, inOrder, openInOrder, orderFor, orderKind, setViewerOrder, verbLabel, viewerContext, viewerItemId, viewerKey,
  waysToOpen,
} from './viewers.js';

export function typeIcon(id) {
  const src = typeIconSrc(id);
  if (src) return el('img', { class: 'type-icon', src, alt: '', title: typeName(id) });
  // No icon from any plugin: the app's generic one, in the type's colour.
  return el('span', { class: 'type-icon', style: `color:${typeColour(id)}`, title: typeName(id) }, icon('media', { size: 14 }));
}

/** Where the user may download item `i` from. */
function downloadableSources(i) {
  const raw = Array.isArray(i.sources) && i.sources.length
    ? i.sources.map((s) => ({ plugin: s.plugin, item_id: s.item_id || i.id }))
    : (i.plugin && i.id ? [{ plugin: i.plugin, item_id: i.id }] : []);
  const seen = new Set();
  return raw.filter((s) => {
    if (!s.plugin || !s.item_id) return false;
    const key = `${s.plugin}:${s.item_id}`;
    if (seen.has(key)) return false;
    seen.add(key);
    return canAt(s.plugin, 'download_media') && offersFor(cache.plugins.find((x) => x.id === s.plugin), 'assets', i.media_type);
  });
}

/** Downloads `url` as `filename`, `btn` showing it's under way. */
async function runDownload(btn, url, filename) {
  const prev = btn.textContent;
  btn.disabled = true;
  btn.textContent = 'Downloading…';
  try {
    await triggerDownload(await downloadFrom(url), filename);
  } catch (err) {
    toast('Download failed: ' + (err.message || err), true);
  } finally {
    btn.disabled = false;
    btn.textContent = prev;
  }
}

/** One downloadable asset of item `i` from `src`, with its button. */
function assetRow(i, src, a) {
  const dlBtn = el('button', {
    class: 'btn btn-xs',
    type: 'button',
    onclick: () => runDownload(dlBtn, downloadFileUrl(src.plugin, i.media_type, src.item_id, a.id), a.filename || a.id),
  }, 'Download');
  const role = String(a.role || 'other').toLowerCase();
  const meta = [
    a.language ? a.language.toUpperCase() : '',
    bytes(a.size_bytes),
  ].filter(Boolean).join(' · ');
  return el('div', { class: 'download-asset-row' }, [
    el('div', { class: 'download-asset-info' }, [
      el('span', { class: 'tag download-role role-' + role }, role),
      el('span', { class: 'download-asset-name', title: a.filename || a.id }, a.filename || a.id),
      meta ? el('span', { class: 'muted text-xs shrink-0' }, meta) : null,
    ]),
    dlBtn,
  ]);
}

/** The downloads panel's head for `src`: which source (when there are
 *  several, `pick`ing another) and the whole item as a zip. */
function downloadHead(i, src, dlSources, assets, pick) {
  const headControls = [];
  if (dlSources.length > 1) {
    headControls.push(el('select', {
      class: 'field-input field-compact',
      onchange: (e) => {
        const next = dlSources[Number(e.target.value)];
        if (next) pick(next);
      },
    }, dlSources.map((s, idx) => el('option', { value: String(idx), selected: s === src ? '' : null }, pluginName(s.plugin)))));
  }
  const zipBtn = el('button', {
    class: 'btn btn-primary btn-xs',
    type: 'button',
    disabled: assets.length ? null : '',
    onclick: () => runDownload(
      zipBtn,
      downloadBundleUrl(src.plugin, i.media_type, src.item_id),
      `${(i.title || i.id).replace(/[^a-z0-9._ -]+/gi, '_').trim() || 'download'}.zip`,
    ),
  }, 'Download all (.zip)');
  headControls.push(zipBtn);
  return el('div', { class: 'download-panel-head' }, [
    el('span', { class: 'text-sm text-strong' }, `Downloads (${pluginName(src.plugin)})`),
    el('div', { class: 'inline-flex gap-6 items-center' }, headControls),
  ]);
}

function buildDownloadPanel(i, dlSources) {
  const panel = el('div', { class: 'download-panel', hidden: true });
  let active = dlSources[0];
  let loadedFor = null;

  const load = async (src) => {
    active = src;
    const asked = `${src.plugin}:${src.item_id}`;
    loadedFor = asked;
    panel.replaceChildren(el('div', { class: 'muted text-sm' }, 'Loading downloadable assets…'));
    try {
      const res = await api.itemAssets(src.plugin, i.media_type, src.item_id);
      if (loadedFor !== asked) return; // another source was chosen since
      const assets = Array.isArray(res && res.assets) ? res.assets : [];
      const list = el('div', { class: 'download-asset-list' }, assets.length
        ? assets.map((a) => assetRow(i, src, a))
        : el('div', { class: 'muted text-sm' }, 'No downloadable files reported for this item.'));
      panel.replaceChildren(downloadHead(i, src, dlSources, assets, load), list);
    } catch (err) {
      if (loadedFor !== asked) return;
      loadedFor = null; // opened again, it's asked again
      panel.replaceChildren(failed("Couldn't load the files", err, () => load(src)));
    }
  };

  return {
    panel,
    toggle: () => {
      panel.hidden = !panel.hidden;
      if (!panel.hidden && loadedFor !== `${active.plugin}:${active.item_id}`) {
        load(active);
      }
    },
  };
}

/** Item `i`'s source that is the copy `of`, if it's one of its others. */
const copyOf = (i, of) => (i.sources || []).find((s) => s.plugin === of.plugin && s.item_id === of.item_id);

/** The copy of item `i` kept whole on this device, or null: none, when that can't be read. */
const keptHere = async (i) => keptCopy(await readOr("what's kept offline", api.kept(), null), i);

/** Opens item `i` with `viewer`: a link viewer's address elsewhere, a
 *  component viewer or a session in the overlay, once a device keeping a copy of its
 *  server has synced (`say`ing so), for the server's latest saves and
 *  progress. Throws when it can't, for the next to be tried. */
async function openWith(i, viewer, say) {
  const kind = viewer.open && viewer.open.kind;
  if (kind === 'link') {
    // A link viewer opens its own plugin's item (matchingViewers made sure it has it).
    const res = await api.openViewer(viewer.plugin, viewer.id, viewerItemId(i, viewer), i.media_type);
    if (!res || !webLink(res.url)) throw new Error('it gave no address to open');
    openExternal(res.url);
  } else if (kind === 'component' || kind === 'session') {
    const notSynced = await syncNow(say, { of: i });
    if (notSynced) toast(notSynced, true);
    // Kept here, that's the copy opened, whichever was picked: it plays
    // with the server away, and nothing is fetched again.
    const away = runsOn(cache.plugins, viewer.plugin);
    const kept = (viewer.source || away) && await keptHere(i);
    const copy = kept ? { ...copyOf(i, kept), plugin: kept.plugin, item_id: kept.item_id } : viewer.source;
    const host = createHost({
      plugin: viewer.plugin,
      ...hostSide(viewer.plugin),
      mediaType: i.media_type,
      branding: cache.branding,
      // One place in the title, whichever copy it was reached in.
      placeOf: [i.plugin, i.media_type, i.id],
      context: viewerContext(i, copy, itemContext(i)),
    });
    const inAppList = (cache.contributions && cache.contributions.in_app) || [];
    const opened = { plugin: (copy || i).plugin, media_type: i.media_type, item_id: copy ? copy.item_id : i.id };
    openViewerOverlay(viewer, i, kind === 'session' ? sessionHost(host, viewer, opened) : host, {
      trusted: inAppList.includes(viewer.plugin),
      // Where its miniplayer was left, for this media type.
      place: mine().slot(`viewer.mini.${i.media_type}`),
      // What to say if the viewer, the server's, can't be reached.
      kept: kept && away ? keptButNotOpened(i.title || i.id, pluginName(viewer.plugin), cache.plugins) : null,
    });
  } else {
    throw new Error('this app can\'t open its kind of viewer');
  }
}

const viewerName = (v) => `${v.label || pluginName(v.plugin)}${v.source ? `, from ${pluginName(v.source.plugin)}` : ''}`;
const skippedText = (skipped) => skipped.map((s) => `${viewerName(s.viewer)}: ${s.missing}`).join('; ');

/** Opens `i` with the first of `ordered` that can, `say`ing which it's
 *  trying, an admin asked for what it waits to have approved; any skipped
 *  are said, with why, and none at all is an error. */
async function openFirst(i, ordered, say) {
  const asked = new Map();
  const approved = (v) => {
    if (isDemo() || !can('manage_plugins')) return null;
    if (!asked.has(v.plugin)) asked.set(v.plugin, approveFiles(v.plugin));
    return asked.get(v.plugin);
  };
  const { opened, skipped } = await openInOrder(ordered, {
    available: async (v) => {
      await approved(v);
      say(`Checking ${viewerName(v)}…`);
      const missing = v.threads ? await threadsMissing(v, cache.contributions && cache.contributions.threads) : null;
      if (missing || !v.check) return { available: !missing, missing };
      return api.viewerAvailable(v.plugin, v.id, (v.source || i).asset_types || []);
    },
    open: async (v) => {
      await approved(v);
      say(`Opening ${viewerName(v)}…`);
      return openWith(i, v, say);
    },
    skipped: (v, missing) => console.warn(`Viewer ${viewerKey(v)} skipped:`, missing),
  });
  if (!opened) {
    console.error('No viewer could open', i.id, skipped);
    toast(`Nothing here could open it. ${skippedText(skipped)}`, true);
  } else if (skipped.length) {
    toast(`Opened with ${viewerName(opened)}. Skipped ${skippedText(skipped)}`);
  }
}

/** `openFirst`, by `btn`, which says how it goes. */
async function openBy(btn, i, ordered) {
  const prev = btn.textContent;
  btn.disabled = true;
  try {
    await openFirst(i, ordered, (s) => { btn.textContent = s; });
  } finally {
    btn.disabled = false;
    btn.textContent = prev;
  }
}

const viewersOf = (i) => waysToOpen(i, cache.contributions && cache.contributions.viewers);

/** Item `i` in the viewer this device opens its media type in first, where
 *  the user got to; nothing opening it, in the inspector (`showItem`). */
export async function openItem(i, fields, scope) {
  const matches = viewersOf(i);
  if (!matches.length) {
    showItem(i, fields, scope);
    return;
  }
  const settings = await readOr('your settings', mySettings(), {});
  await openFirst(i, inOrder(matches, orderFor(settings, deviceId(), i, matches), i.asset_types), toast);
}

const FIT_WORDS = { well: 'works well', partly: 'partly works', untried: 'not tried' };

/** What a plugin says of how well its viewer opens a kind, as a line; one
 *  that works well, or says nothing, none. */
const fitText = (fit) => (!fit || fit.is === 'well' ? (fit && fit.why) || ''
  : [FIT_WORDS[fit.is], fit.why].filter(Boolean).join(': ').replace(/^./, (c) => c.toUpperCase()));

/** One primary viewer button (`Read` / `Play` / `Launch`) when one or more
 *  contributed viewers match `i.asset_types`: it tries them in the order
 *  this device keeps for its kind (Your settings → Ways to open).
 *  With more than one, a picker beside it puts the one chosen first. How
 *  well the first opens this kind, where its plugin says, is under them. */
function buildViewerControls(i) {
  const matches = viewersOf(i);
  if (!matches.length) return [];
  const device = deviceId();
  const kind = orderKind(i, matches);
  const fit = (v) => fitOf(v, (v.source || i).asset_types);
  const note = el('p', { class: 'muted text-sm viewer-fit' });
  let order = [];
  let ordered = matches;
  const btn = el('button', { class: 'btn btn-primary', type: 'button', onclick: () => openBy(btn, i, ordered) }, verbLabel(matches[0].verb));
  const picker = matches.length > 1 ? el('select', {
    class: 'field-input field-compact',
    'aria-label': 'Choose what opens it first',
    onchange: async (e) => {
      const first = e.target.value;
      try {
        const s = await updateMySettings((s) => { setViewerOrder(s, device, kind, [first, ...order.filter((k) => k !== first)]); });
        show(orderFor(s, device, i, matches));
      } catch (err) {
        toast(notSaved(err), true);
        show(order);
      }
    },
  }) : null;
  const show = (next) => {
    order = next;
    ordered = inOrder(matches, order, i.asset_types);
    note.textContent = fitText(fit(ordered[0]));
    note.hidden = !note.textContent;
    btn.textContent = verbLabel(ordered[0].verb);
    if (picker) {
      picker.replaceChildren(...ordered.map((v) => el('option', { value: viewerKey(v) }, [viewerName(v), FIT_WORDS[fit(v)?.is]].filter(Boolean).join(': '))));
      picker.value = viewerKey(ordered[0]);
    }
  };
  show(order);
  readOr('your settings', mySettings(), {}).then((s) => show(orderFor(s, device, i, matches)));
  return picker ? [btn, picker, note] : [btn, note];
}

/** Whether a declared field should span full width (tags or multi-line / long values),
 *  decided strictly by declared `kind` and rendered value length — never by field id or name. */
export function isWideField(field, valueText) {
  if (field && field.kind === 'tags') return true;
  const s = String(valueText || '');
  return s.includes('\n') || s.length > 48;
}

/** The inspector's head: `i`'s title and subtitle over its `image`, and its
 *  `backdrop` (else the image again) behind; either only as `imageSrc`
 *  allows. */
function buildHero(i, backdropUrl = null) {
  const image = imageSrc(i.image) && i.image;
  const backdrop = imageSrc(backdropUrl) && backdropUrl;
  const backdropSrc = backdrop || image;
  const isFallbackBackdrop = !backdrop && !!image;
  const hasArt = !!backdropSrc;

  const backdropNode = backdropSrc ? el('div', { class: 'inspector-backdrop-wrap' }, picture(backdropSrc, {
    of: i.title, class: 'inspector-backdrop' + (isFallbackBackdrop ? ' is-poster' : ''), 'aria-hidden': 'true',
  })) : null;
  const poster = picture(image, { of: i.title, class: 'inspector-poster', cover: true });

  return el('div', { class: 'inspector-hero' + (hasArt ? '' : ' no-art') }, [
    backdropNode,
    el('div', { class: 'inspector-hero-head' + (poster ? ' has-poster' : '') }, [
      poster,
      el('div', { class: 'inspector-hero-title' }, [
        el('h2', {}, i.title),
        i.subtitle ? el('div', { class: 'muted text-sm' }, i.subtitle) : null,
      ]),
    ]),
  ]);
}

/** One labelled cell of the inspector's fields grid. */
function fieldCell(label, value, wide = false) {
  return el('div', { class: 'inspector-field' + (wide ? ' inspector-field-wide' : '') }, [
    el('div', { class: 'inspector-field-label' }, label),
    value,
  ]);
}

const fieldVal = (text) => el('div', { class: 'inspector-field-val' }, text);

/** The fields grid: `cells`, then whether it's had. */
function fieldsGrid(cells, available) {
  return el('div', { class: 'inspector-fields' }, [...cells, fieldCell('Have it', fieldVal(available ? 'Yes' : 'Not yet'))]);
}

/** Item `i`'s declared `fields` (its media type's), as grid cells: a tags
 *  field's values each a link to everything with it, with what plugins in
 *  `within` offer for that tag (tag.action); then its own tags. */
function declaredCells(i, fields, within) {
  const byId = new Map((fields || []).map((f) => [f.id, f]));
  const cells = [];
  for (const k of Object.keys(i.fields || {}).filter((x) => byId.has(x) && x !== OWN)) {
    const f = byId.get(k);
    const raw = i.fields[k];
    const rendered = fieldText(f, raw);
    if (!rendered) continue;
    const valNode = f.kind === 'tags' && Array.isArray(raw)
      ? el('div', { class: 'inspector-tags' }, raw.filter(Boolean).map((t) => el('span', { class: 'inline-flex items-center' }, [
        tagLink(f, String(t)),
        drawSlot('tag.action', { prefix: f.id, value: String(t) }, within),
      ])))
      : fieldVal(rendered);
    cells.push(fieldCell(f.label, valNode, isWideField(f, rendered)));
  }
  const own = ownTags(i);
  if (own) cells.push(fieldCell('Tags', own, true));
  return cells;
}

/** "Open in <plugin> ↗" for `link`, when it's a web link. */
function openButton(link, plugin) {
  return webLink(link) ? el('button', { class: 'btn', onclick: () => openExternal(link) }, `Open in ${pluginName(plugin)} ↗`) : null;
}

/** The actions row, when there are any. */
function actionsRow(nodes) {
  const shown = nodes.filter(Boolean);
  return shown.length ? el('div', { class: 'inspector-actions' }, shown) : null;
}

/** The "IDs" and "From" pairs, plus `more`, folded under Details. */
function detailsBlock(externalIds, from, more = []) {
  const pairs = [
    ...(externalIds.length ? [['IDs', externalIds.map(([k, v]) => `${k}:${v}`).join(' · ')]] : []),
    from ? ['From', from] : null,
    ...more,
  ].filter(Boolean);
  return pairs.length ? el('details', { class: 'inspector-details' }, [el('summary', {}, 'Details'), props(pairs)]) : null;
}

const pluginLink = (plugin) => el('a', { href: '#plugins', class: 'link' }, pluginName(plugin));

/** Whether item `i` can be kept offline here: this device keeps a copy of
 *  its server, and the item is the server's (its plugin doesn't run here). */
function keepable(i) {
  return !!(cache.keepsCopyOf && i.plugin && i.id && can('keep_offline') && !runHere(cache.plugins).some((p) => p.id === i.plugin));
}

/** Item `i` in the inspector, within `scope` (where it was opened from; the
 *  app's root, opened from no screen): what plugins add to it is what that
 *  scope holds for its media type. */
export function showItem(i, fields, scope = appScope()) {
  const within = scope.forItem(i);
  const sources = Array.isArray(i.sources) && i.sources.length > 1 ? i.sources : null;
  const externalIds = Object.entries(i.external_ids || {});
  const aliases = Array.isArray(i.aliases) ? i.aliases.filter((a) => a && a.title) : [];
  const variants = Array.isArray(i.variants) ? i.variants.filter(Boolean) : [];
  const parts = Array.isArray(i.parts) ? i.parts : [];
  const onHand = Array.isArray(i.available_variants) ? i.available_variants : [];
  const files = Array.isArray(i.files) ? i.files.filter((f) => f && f.name) : [];
  const openButtons = sources ? sources.map((s) => openButton(s.link, s.plugin)) : [openButton(i.link, i.plugin)];
  const dlSources = isDemo() ? [] : downloadableSources(i);
  const dlUi = dlSources.length ? buildDownloadPanel(i, dlSources) : null;
  const actions = actionsRow([
    ...buildViewerControls(i),
    dlUi ? el('button', { class: 'btn', type: 'button', onclick: () => dlUi.toggle() }, '⬇ Download') : null,
    keepable(i) ? keepControl(i) : null,
    ...openButtons,
    ...within.fills('item.action').map((f) => drawFill(f, within, contextOf(f, i, itemContext(i)))),
  ]);

  const metaPairs = [
    ...(aliases.length ? [['Also known as', aliases.map((a) => (a.lang ? `${a.title} (${a.lang})` : a.title)).join(', ')]] : []),
    ...(variants.length ? [['Variants', variants.map((v) => (onHand.includes(v) ? `${v} (have)` : v)).join(', ')]] : []),
  ];

  const from = sources
    ? el('span', {}, sources.map((s, idx) => el('span', {}, [idx ? ' · ' : '', pluginLink(s.plugin)])))
    : (i.plugin ? pluginLink(i.plugin) : null);
  const filePaths = files.length ? [['File paths', el('div', { class: 'inspector-file-paths' }, files.map((f) => el('div', {}, f.name)))]] : [];

  openInspector(typeName(i.media_type), [
    buildHero(i, i.artwork && i.artwork.backdrop),
    actions,
    dlUi ? dlUi.panel : null,
    i.overview ? el('p', { class: 'inspector-overview text-sm leading-relaxed' }, i.overview) : null,
    fieldsGrid(declaredCells(i, fields, within), i.available),
    metaPairs.length ? props(metaPairs) : null,
    parts.length ? el('div', { class: 'mt-12' }, [
      el('div', { class: 'group-head p-0 mb-6' }, [el('span', {}, 'Parts'), el('span', {}, String(parts.length))]),
      el('div', { class: 'rows' }, parts.map((p) => el('div', { class: 'row static tight' }, [
        p.image ? picture(p.image, { of: p.label || p.id, class: 'row-thumb', cover: true, instead: () => typeIcon(i.media_type) }) : null,
        el('span', { class: 'row-title text-sm' }, p.label || p.id),
        p.released ? el('span', { class: 'row-sub text-xs' }, p.released) : null,
        el('span', { class: 'row-meta' }, [
          Array.isArray(p.parts) && p.parts.length ? el('span', { class: 'muted text-xs' }, `${p.parts.length} sub-items`) : null,
          el('span', { class: 'tag' + (p.available ? ' ok' : '') }, p.available ? 'Have' : 'Missing'),
        ]),
      ]))),
    ]) : null,
    files.length ? el('div', { class: 'mt-12' }, [
      el('div', { class: 'group-head p-0 mb-6' }, [el('span', {}, 'Files'), el('span', {}, String(files.length))]),
      el('div', { class: 'rows' }, files.map((f) => el('div', { class: 'row static tight' }, [
        el('span', { class: 'row-title text-sm' }, [
          f.name,
          provenance(f.release) ? el('div', { class: 'muted text-xs' }, provenance(f.release)) : null,
        ]),
        el('span', { class: 'row-meta' }, [
          f.kind ? el('span', { class: 'tag' }, f.kind) : null,
          f.variant ? el('span', { class: 'muted text-xs' }, f.variant) : null,
          f.size_bytes ? el('span', { class: 'muted text-xs' }, bytes(f.size_bytes)) : null,
        ]),
      ]))),
    ]) : null,
    ...within.fills('item.panel').map((f) => drawFill(f, within, contextOf(f, i, itemContext(i)))),
    detailsBlock(externalIds, from, filePaths),
  ]);
}

/** Calendar entry `e` in the inspector: what happens and when. An entry
 *  isn't a library item, so it has no item.* fills, downloads or viewers. */
export function showEntry(e) {
  const when = new Date(e.at);
  const date = when.toLocaleDateString(undefined, {
    weekday: 'long', day: 'numeric', month: 'long', year: 'numeric',
    ...(e.all_day ? { timeZone: 'UTC' } : {}),
  });
  const whenText = e.all_day ? date : `${date}, ${when.toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' })}`;
  openInspector(typeName(e.media_type), [
    buildHero(e),
    actionsRow([openButton(e.link, e.plugin)]),
    fieldsGrid([fieldCell('What', fieldVal(e.label)), fieldCell('When', fieldVal(whenText))], !!e.available),
    detailsBlock(Object.entries(e.external_ids || {}), e.plugin ? pluginLink(e.plugin) : null),
  ]);
}

/** What an item.* fill is told about the item it's shown for. A library
 *  item is in a library; a search result says whether it is. `releases`:
 *  the releases its files came from, where known. */
const itemContext = (i) => ({
  plugin: i.plugin,
  media_type: i.media_type,
  item_id: i.id,
  title: i.title,
  image: i.image || undefined,
  in_library: i.in_library != null ? !!i.in_library : true,
  external_ids: i.external_ids && Object.keys(i.external_ids).length ? i.external_ids : undefined,
  sources: Array.isArray(i.sources) && i.sources.length ? i.sources.map(({ plugin, item_id }) => ({ plugin, item_id })) : undefined,
  variants: Array.isArray(i.variants) && i.variants.length ? i.variants : undefined,
  releases: fileReleases(i),
});

/** The names of the releases `i`'s files came from, once each; none known,
 *  undefined. */
function fileReleases(i) {
  const names = (Array.isArray(i.files) ? i.files : []).map((f) => f && f.release && f.release.name).filter(Boolean);
  return names.length ? [...new Set(names)] : undefined;
}
