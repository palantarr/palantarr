// The sidebar's views, grouped and foldable, with the user's own icons for
// media types, their shelves and what each is browsed by; and a plugin's
// view, drawn.

import { api } from './api.js';
import { browseField, browseLinks, browseShown, browseToggle, withBrowse } from './browse.js';
import { el, imageSrc, readOr, toast } from './dom.js';
import { icon } from './icons.js';
import { screen } from './frame.js';
import {
  appScope, cache, hostFor, markActiveNav, pageHead, pluginName, refreshMediaTypes, save, saveShelves, typesFor, updateMySettings,
} from '../app.js';
import { typeIcon } from './item.js';
import { viewTypes } from './offers.js';
import { resolved } from './reading.js';
import { shelvesOf } from './shelves.js';

async function setSidebarFolded(key, folded) {
  cache.folded = { ...(cache.folded || {}), [key]: !!folded };
  await save(() => updateMySettings((s) => { s.sidebar_folded = { ...(s.sidebar_folded || {}), [key]: !!folded }; }));
}

// ── The user's icons for media types ──────────────────────────────────
// Theirs, over the plugins' (kept in their settings). Only image data:
// URLs: the setting is theirs to write.
export const TYPE_ICON_PX = 48;
const isIconUrl = (v) => typeof v === 'string' && /^data:image\/(png|jpeg|webp|gif);base64,/.test(v);
export const onlyIcons = (o) => Object.fromEntries(Object.entries(o && typeof o === 'object' ? o : {}).filter(([, v]) => isIconUrl(v)));

/** Sets (or, with null, clears) the user's icon for a media type. */
export async function saveTypeIcon(id, dataUrl) {
  const icons = { ...(cache.typeIcons || {}) };
  if (dataUrl) icons[id] = dataUrl; else delete icons[id];
  await updateMySettings((s) => { if (Object.keys(icons).length) s.type_icons = icons; else delete s.type_icons; });
  cache.typeIcons = icons;
  renderViewsNav();
}

/** A media type's icon: the user's, else its plugin's, else none. */
export function typeIconSrc(id) {
  const own = cache.typeIcons && cache.typeIcons[id];
  if (isIconUrl(own)) return own;
  const t = cache.mediaTypes.find((m) => m.id === id);
  return t ? imageSrc(t.icon) : null;
}

/** Lists (or not) media type `id`'s values in the sidebar, for the user. */
export async function saveBrowse(id, shown) {
  const s = await updateMySettings((s) => { s.sidebar_browse = withBrowse(s.sidebar_browse, id, shown); });
  cache.browse = s.sidebar_browse;
  renderViewsNav();
}

/** The icon of the option a shelf's one filter picks in `mediaTypeId`'s
 *  fields, if it has one. */
function filterOptionIcon(mediaTypeId, filters) {
  const set = Object.entries(filters);
  if (set.length !== 1) return null;
  const [fieldId, val] = set[0];
  const mt = (cache.mediaTypes || []).find((m) => m.id === mediaTypeId);
  const field = mt && Array.isArray(mt.fields) ? mt.fields.find((f) => f.id === fieldId) : null;
  const opt = field && Array.isArray(field.options)
    ? field.options.find((o) => String(o.value).toLowerCase() === String(val).toLowerCase())
    : null;
  return imageSrc(opt && opt.icon);
}

/** The link to one of the user's shelves under media type `t` of view `v`,
 *  with its remove button. */
function shelfRow(v, t, shelf) {
  const optIcon = filterOptionIcon(t.id, shelf.filters);
  const shelfLink = el('a', {
    class: 'nav-filter-link',
    href: `#view?${new URLSearchParams({ plugin: v.plugin, id: v.id, type: t.id, shelf: shelf.id })}`,
    'data-route': 'view',
    'data-exact': '1',
    title: `${t.name}: ${shelf.label}`,
  }, [
    el('span', { class: 'nav-icon' }, optIcon
      ? el('img', { class: 'type-icon', src: optIcon, alt: '' })
      : el('span', { class: 'nav-filter-dot' })),
    el('span', { class: 'nav-filter-label' }, shelf.label),
  ]);
  const remove = el('button', {
    class: 'nav-remove',
    type: 'button',
    title: `Remove "${shelf.label}"`,
    'aria-label': `Remove the shelf ${shelf.label}`,
    onclick: async (e) => {
      e.preventDefault();
      e.stopPropagation();
      const rest = shelvesOf(cache.savedLibraryFilters, t.id).filter((x) => x.id !== shelf.id);
      if (await save(() => saveShelves(t.id, rest))) toast(`Removed "${shelf.label}"`);
    },
  }, '×');
  return el('div', { class: 'nav-filter-row' }, [shelfLink, remove]);
}

/** What the sidebar shows of the values its libraries are browsed by, each
 *  drawn again (`draw()`) when the summary is read. */
let browseLists = [];

/** The media types whose every value is listed, until the page is left. */
const browseOpen = new Set();

/** A line where media type `t`'s values go, until they come. */
const browseLine = (children) => el('div', { class: 'nav-group-empty', role: 'status' }, children);

/** Under media type `t` of view `v`, the values of the field it's browsed
 *  by, unless the user turned them off: from the library's summary, so
 *  they're read with the counts and never by themselves. */
function browseList(v, t) {
  const field = browseField(t);
  if (!field || !browseShown(cache.browse, t.id)) return [];
  const box = el('div', { class: 'nav-browse', role: 'group', 'aria-label': `${t.name}: ${field.label}` });
  let drawn = null;
  const draw = () => {
    const { browse } = counts.get(t.id) || {};
    const every = browseOpen.has(t.id);
    const links = browseLinks(v, t, browse, every);
    const says = links.length ? browseToggle(browse, every) : null;
    const now = JSON.stringify([links, says, countsRead]);
    if (now === drawn) return;
    drawn = now;
    const held = box.contains(document.activeElement) && navControl(document.activeElement);
    box.replaceChildren(...(links.length || countsRead === 'read' ? links.map(browseRow) : [browseWaiting()]));
    if (says) box.append(browseButton(t, says, every, toggle));
    box.hidden = !box.childElementCount;
    if (held) [...box.querySelectorAll('a, button')].find((n) => navControl(n) === held)?.focus();
  };
  // Then at the first of them all, or back at the button that lists them.
  const toggle = () => {
    if (!browseOpen.delete(t.id)) browseOpen.add(t.id);
    draw();
    markActiveNav();
    box.querySelector(browseOpen.has(t.id) ? 'a' : '.nav-more')?.focus();
  };
  browseLists.push(draw);
  draw();
  return [box];
}

/** The button listing every value of media type `t`, or fewer again. */
function browseButton(t, says, every, onclick) {
  return el('div', { class: 'nav-filter-row' }, el('button', {
    class: 'nav-more', type: 'button', 'data-folds': `values:${t.id}`, 'aria-expanded': String(every), onclick,
  }, says));
}

/** Before the values were ever read: that they're coming, or failed. */
function browseWaiting() {
  if (countsRead !== 'failed') return browseLine('Loading…'); // told: below, once it has failed
  return browseLine(["Couldn't load ", el('button', { class: 'btn btn-xs', type: 'button', onclick: () => refreshLibraryCounts() }, 'Retry')]);
}

function browseRow({ href, label, title, icon: src, total }) {
  return el('div', { class: 'nav-filter-row' }, el('a', { class: 'nav-filter-link', href, 'data-route': 'view', 'data-exact': '1', title }, [
    el('span', { class: 'nav-icon' }, imageSrc(src) ? el('img', { class: 'type-icon', src: imageSrc(src), alt: '' }) : null),
    el('span', { class: 'nav-filter-label' }, label),
    total === null ? null : el('span', { class: 'nav-count' }, total.toLocaleString()),
  ]));
}

/** A view that takes a media type: a link per type, each with what it's
 *  browsed by and the user's shelves of it. */
function mediaTypeLinks(v) {
  const types = viewTypes(v, typesFor(v.plugin));
  if (!types.length) return [el('div', { class: 'nav-group-empty' }, 'No media yet: add a plugin')];
  return types.flatMap((t) => [
    typeRow(t, el('a', {
      href: `#view?${new URLSearchParams({ plugin: v.plugin, id: v.id, type: t.id })}`, 'data-route': 'view', 'data-exact': '1',
    }, [el('span', { class: 'nav-icon' }, typeIcon(t.id)), el('span', {}, t.name),
      el('span', { class: 'nav-count', 'data-count-type': t.id }, countText(t.id))])),
    ...browseList(v, t),
    ...shelvesOf(cache.savedLibraryFilters, t.id).map((shelf) => shelfRow(v, t, shelf)),
  ]);
}

/** The chevron folding what's under `label` away and back, telling
 *  `fold(folded)`. */
function chevronButton(label, folded, fold) {
  const said = () => `${folded ? 'Expand' : 'Collapse'} ${label}`;
  const chevron = el('button', { class: 'nav-chevron', type: 'button', 'data-folds': label });
  const draw = () => {
    chevron.textContent = folded ? '▸' : '▾';
    chevron.setAttribute('aria-expanded', folded ? 'false' : 'true');
    chevron.setAttribute('aria-label', said());
    chevron.title = said();
  };
  chevron.addEventListener('click', (e) => {
    e.preventDefault();
    e.stopPropagation();
    folded = !folded;
    draw();
    fold(folded);
  });
  draw();
  return chevron;
}

/** Media type `t`'s link (`link`), with the chevron hiding the values it's
 *  browsed by, for the user, where it is by a field. */
function typeRow(t, link) {
  const field = browseField(t);
  if (!field) return link;
  const name = `${t.name}: ${field.label}`;
  const chevron = chevronButton(name, !browseShown(cache.browse, t.id), async (hidden) => {
    if (!await save(() => saveBrowse(t.id, !hidden))) renderViewsNav();
  });
  // Nothing to hide while it has fewer than two values.
  const draw = () => { chevron.hidden = countsRead === 'read' && !(counts.get(t.id) || {}).browse; };
  browseLists.push(draw);
  draw();
  return el('div', { class: 'nav-row' }, [link, chevron]);
}

/** A view's sidebar entry: its link, and for one that takes a media type,
 *  each type under a fold of its own (remembered as the user's). */
function viewEntry(v) {
  const href = `#view?${new URLSearchParams({ plugin: v.plugin, id: v.id })}`;
  const link = el('a', { href, 'data-route': 'view', 'data-exact': '1', title: `${v.label} (${pluginName(v.plugin)})` }, [
    el('span', { class: 'nav-icon' }, imageSrc(v.icon) ? el('img', { class: 'type-icon', src: imageSrc(v.icon), alt: '' }) : icon('plugins')),
    el('span', {}, v.label),
  ]);
  if (!v.by_media_type) return [link];
  const foldKey = `${v.plugin}:${v.id}`;
  let folded = !!(cache.folded && cache.folded[foldKey]);
  const children = el('div', { class: 'nav-children', hidden: folded ? '' : null }, mediaTypeLinks(v));
  const chevron = chevronButton(v.label, folded, (now) => {
    folded = now;
    children.hidden = folded;
    setSidebarFolded(foldKey, folded);
  });
  return [el('div', { class: 'nav-row' }, [link, chevron]), children];
}

/** A sidebar heading (`head`, its icon and label) folding `nodes` away,
 *  remembered under `foldKey`: the heading's button, then the nodes. */
function foldableHeading(foldKey, head, nodes, title = null) {
  let folded = !!(cache.folded && cache.folded[foldKey]);
  const children = el('div', { class: 'nav-children', hidden: folded ? '' : null }, nodes);
  const chevron = el('span', { class: 'nav-chevron-inline', 'aria-hidden': 'true' }, folded ? '▸' : '▾');
  const toggleBtn = el('button', {
    class: 'nav-group-btn',
    type: 'button',
    'data-folds': foldKey,
    'aria-expanded': folded ? 'false' : 'true',
    title,
    onclick: () => {
      folded = !folded;
      children.hidden = folded;
      chevron.textContent = folded ? '▸' : '▾';
      toggleBtn.setAttribute('aria-expanded', folded ? 'false' : 'true');
      setSidebarFolded(foldKey, folded);
    },
  }, [...head, chevron]);
  return [toggleBtn, children];
}

/** A plugin's sidebar group of `views`: a foldable heading (unless it
 *  isn't collapsible) and its views' entries. */
function groupEntry(g, views) {
  const title = `${g.label} (${pluginName(g.plugin)})`;
  const head = [
    el('span', { class: 'nav-icon' }, imageSrc(g.icon) ? el('img', { class: 'type-icon', src: imageSrc(g.icon), alt: '' }) : icon('plugins')),
    el('span', { class: 'nav-group-label' }, g.label),
  ];
  const nodes = views.flatMap(viewEntry);
  if (g.collapsible === false) {
    return [el('div', { class: 'nav-group-static', title }, head), el('div', { class: 'nav-children' }, nodes)];
  }
  return foldableHeading(`group:${g.id}`, head, nodes, title);
}

/** What sidebar control `node` is, drawn anew or not: where it goes, or
 *  what it folds; null, none. */
const navControl = (node) => (node && node.closest('.sidebar nav') && (node.getAttribute('href') || node.dataset.folds)) || null;

/** The sidebar's entries in `section` (main or admin): ungrouped views and
 *  plugins' groups with views, by their order then label. */
function sectionEntries(section) {
  const viewGroups = (cache.contributions && cache.contributions.view_groups) || {};
  const allGroups = (cache.contributions && cache.contributions.sidebar_groups) || [];
  const allViews = ((cache.contributions && cache.contributions.views) || []).filter((x) => !x.unlisted);
  const groupsById = new Map();
  for (const g of allGroups) {
    if ((g.section || 'main') === section) groupsById.set(g.id, { group: g, views: [] });
  }
  const ungrouped = [];
  for (const v of allViews) {
    const gid = viewGroups[`${v.plugin}:${v.id}`];
    if (gid && groupsById.has(gid)) {
      groupsById.get(gid).views.push(v);
    } else if ((v.section || 'main') === section && (!gid || !allGroups.some((g) => g.id === gid))) {
      ungrouped.push(v);
    }
  }
  const entries = [
    ...ungrouped.map((v) => ({ order: v.order || 0, label: v.label || '', nodes: () => viewEntry(v) })),
    ...[...groupsById.values()]
      .filter((e) => e.views.length > 0)
      .map((e) => ({ order: e.group.order || 0, label: e.group.label || '', nodes: () => groupEntry(e.group, e.views) })),
  ];
  entries.sort((a, b) => (a.order - b.order) || a.label.localeCompare(b.label));
  return entries.flatMap((e) => e.nodes());
}

export function renderViewsNav() {
  const held = navControl(document.activeElement);
  browseLists = [];
  for (const [hostId, section] of [['nav-views', 'main'], ['nav-admin-views', 'admin']]) {
    const host = document.getElementById(hostId);
    if (host) host.replaceChildren(...sectionEntries(section));
  }
  const actHost = document.getElementById('nav-activity-views');
  if (actHost) {
    const nodes = sectionEntries('activity');
    actHost.replaceChildren(...(nodes.length
      ? foldableHeading('section:activity', [el('span', { class: 'nav-icon' }, icon('activity')), el('span', { class: 'nav-group-label' }, 'Activity')], nodes)
      : []));
  }
  if (held) [...document.querySelectorAll('.sidebar nav a, .sidebar nav button')].find((n) => navControl(n) === held)?.focus();
  markActiveNav();
  refreshLibraryCounts();
}

// ── The library's counts ─────────────────────────────────────────────
// Each media type's count beside its link: how many it holds, of all
// where some are only wanted (`0/1`); and the values it's browsed by. The
// summary is asked at most once a minute (it reads every library), and a
// type it lacks shows none. One that fails keeps what was last read.
const COUNTS_FOR_MS = 60_000;
let counts = new Map();
let countsAsked = 0;
/** `read` once it ever was; until then `loading`, or `failed`. */
let countsRead = 'loading';

function countText(type) {
  const c = counts.get(type);
  if (!c) return '';
  return c.available < c.total ? `${c.available.toLocaleString()}/${c.total.toLocaleString()}` : c.total.toLocaleString();
}

async function refreshLibraryCounts() {
  if (Date.now() - countsAsked < COUNTS_FOR_MS) return;
  countsAsked = Date.now();
  if (countsRead === 'failed') showCounts('loading');
  const summary = await readOr("the library's counts", api.librarySummary(), null);
  if (!summary) {
    countsAsked = 0;
    if (countsRead !== 'read') showCounts('failed');
    return;
  }
  counts = new Map((summary.counts || []).map((c) => [c.media_type, c]));
  showCounts('read');
}

/** The counts and values as they are now, on the sidebar as it's drawn. */
function showCounts(read) {
  countsRead = read;
  for (const span of document.querySelectorAll('.nav-count[data-count-type]')) span.textContent = countText(span.dataset.countType);
  browseLists.forEach((draw) => draw());
  markActiveNav();
}

export async function renderView(params) {
  await refreshMediaTypes();
  // A link naming what the view reads goes on to the view that does, in the
  // same place in the history.
  const to = resolved(location.hash, cache.contributions.views);
  if (to !== location.hash) {
    location.replace(to);
    // told: by the view it goes on to.
    return el('div', { class: 'loading' }, 'Loading…');
  }
  const plugin = params.get('plugin') || '';
  const id = params.get('id') || '';
  const v = cache.contributions.views.find((x) => x.plugin === plugin && x.id === id);
  if (!v) {
    return el('div', { class: 'card' }, [
      el('h2', {}, 'Not offered right now'),
      el('p', { class: 'muted' }, `No live plugin offers this view. ${pluginName(plugin) || 'Its plugin'} may have stopped: see Plugins and the Doctor.`),
    ]);
  }
  // The route's other parameters are the view's (e.g. what to open).
  const own = Object.fromEntries([...params].filter(([k]) => k !== 'plugin' && k !== 'id'));
  const mediaTypeId = v.by_media_type ? (params.get('type') || '') : '';
  // A view for a type is the root of that type's scope: all it draws, and
  // all it opens, holds that type alone.
  const scope = mediaTypeId ? appScope().narrow([mediaTypeId]) : appScope();
  const bodyEl = el('div', { class: 'page-body' }, screen(v.plugin, v.ui, hostFor(v.plugin, scope, { params: own }), cache.contributions.in_app, { title: v.label, minHeight: 320, focus: true }));

  // Where it's from, unless that's the view's own name.
  const from = pluginName(v.plugin);
  return el('div', {}, [
    pageHead(v.label, from === v.label ? null : 'From ' + from),
    bodyEl,
  ]);
}
