// What a Home widget shows: the shell's own (health, plugins, a button
// panel, custom HTML) and a plugin's `home.widget` fill (a stat, stats, a
// list, or its own component), each drawn into its card's body.

import { api, openExternal, webLink } from './api.js';
import { el, clear, picture } from './dom.js';
import { icon } from './icons.js';
import { runHere, widgetFailed } from './followed.js';
import { screen } from './frame.js';
import { allowedTag, cleanAttribute } from './sanitize.js';
import { defaultButtons } from './widget-params.js';

const HEALTH = { green: ['Healthy', 'ok'], amber: ['Needs attention', 'warn'], red: ['Action required', 'err'] };

export const DEFAULT_HTML = '<h3>Quick notes</h3><p>Edit this widget to add custom HTML, headings, lists, or links.</p>';

/** An app route a plugin gave, if it is one. */
export function safeLink(link) {
  return typeof link === 'string' && /^#[a-z][\w-]*(\?[^\s]*)?$/i.test(link) ? link : null;
}

/** A list fill's `items` into `rows`: each a link where it gives one, with
 *  its picture (its type's icon, `typeIcon`'s, if that doesn't load),
 *  subtitle and day (`dayLabel`'s). */
export function listRows(rows, items, { dayLabel, typeIcon }) {
  clear(rows);
  if (!items.length) rows.appendChild(el('div', { class: 'muted text-sm' }, 'Nothing here.'));
  for (const it of items) {
    const link = safeLink(it.link);
    const external = webLink(it.link);
    rows.appendChild(el(link ? 'a' : 'div', {
      class: 'row',
      ...(link ? { href: link } : {}),
      ...(external ? { onclick: (e) => { e.preventDefault(); openExternal(external); }, href: '#' } : {}),
    }, [
      it.image ? picture(it.image, { of: it.title, class: 'row-thumb', cover: true, instead: () => (it.item ? typeIcon(it.item.media_type) : null) }) : null,
      el('span', { class: 'row-title' }, String(it.title || '')),
      it.subtitle ? el('span', { class: 'row-sub' }, String(it.subtitle)) : null,
      it.at && !Number.isNaN(Date.parse(it.at))
        ? el('span', { class: 'row-meta muted text-xs' }, ((dl) => dl.rel || dl.label)(dayLabel(String(it.at).slice(0, 10))))
        : null,
    ]));
  }
}

/** A number under its label, as `base` styles it: `–` when unknown (never
 *  a reassuring 0), and a link when `href`. */
export function statBox(base, value, label, tone, href, glyph) {
  const unknown = value == null;
  const cls = base + (unknown ? ' unknown' : (tone ? ' ' + tone : '')) + (href ? ' stat-link' : '');
  const kids = [
    el('div', { class: 'stat-head' }, [glyph || null, el('span', { class: 'label' }, label)]),
    el('div', { class: 'value' }, unknown ? '–' : String(value)),
  ];
  return href ? el('a', { class: cls, href, title: label }, kids) : el('div', { class: cls }, kids);
}

/** User-provided HTML for `shell:html` widgets, as a fragment: only the
 *  tags, attributes and URL schemes `sanitize.js` allows. */
function sanitizeHtml(raw) {
  const doc = new DOMParser().parseFromString(String(raw || ''), 'text/html');
  const walk = (node) => {
    for (const child of [...node.childNodes]) {
      if (child.nodeType === Node.TEXT_NODE) continue;
      if (child.nodeType !== Node.ELEMENT_NODE || !allowedTag(child.tagName)) {
        child.remove();
        continue;
      }
      const tag = child.tagName.toLowerCase();
      for (const attr of [...child.attributes]) {
        const kept = cleanAttribute(tag, attr.name, attr.value);
        if (kept === null) child.removeAttribute(attr.name);
        else child.setAttribute(attr.name, kept);
      }
      if (tag === 'a' && /^https?:/i.test(child.getAttribute('href') || '')) {
        child.setAttribute('target', '_blank');
        child.setAttribute('rel', 'noopener noreferrer');
      }
      walk(child);
    }
  };
  walk(doc.body);
  const frag = document.createDocumentFragment();
  while (doc.body.firstChild) frag.appendChild(doc.body.firstChild);
  return frag;
}

function buildFillQuery(widget, timeRange) {
  const q = {};
  if (timeRange) q.time_range = timeRange;
  for (const [k, v] of Object.entries(widget.parameters || {})) {
    if (v != null && v !== '') q[`param.${k}`] = String(v);
  }
  return Object.keys(q).length ? q : undefined;
}

function statCard(value, label, tone, href, glyph, compact = false) {
  return statBox('home-stat' + (compact ? ' compact' : ''), value, label, tone, href, glyph);
}

/** A shell widget's card with its title, when it has one. */
function customWrap(w, kids) {
  return el('div', { class: 'home-custom-wrap' }, [
    w.title ? el('div', { class: 'home-list-head' }, el('h2', {}, w.title)) : null,
    ...kids,
  ]);
}

/** One button of a button panel: a link in the app or out of it, or a
 *  disabled tile without a valid one; null without a label. */
function buttonTile(b) {
  const btnLabel = String((b && b.label) || '').trim();
  if (!btnLabel) return null;
  const rawUrl = String((b && b.url) || '').trim();
  const internal = safeLink(rawUrl);
  const external = webLink(rawUrl);
  const tone = ['accent', 'ok', 'warn', 'err'].includes(b && b.tone) ? ` tone-${b.tone}` : '';
  const iconText = String((b && b.icon) || '').trim();
  const kids = [
    iconText ? el('span', { class: 'home-btn-icon' }, iconText) : null,
    el('span', { class: 'home-btn-label' }, btnLabel),
    external ? el('span', { class: 'home-btn-ext', title: external }, '↗') : null,
  ];
  if (internal) return el('a', { class: `home-btn-tile${tone}`, href: internal, title: `${btnLabel} (${internal})` }, kids);
  if (external) {
    return el('a', {
      class: `home-btn-tile${tone}`,
      href: external,
      title: external,
      onclick: (e) => { e.preventDefault(); openExternal(external); },
    }, kids);
  }
  return el('div', { class: `home-btn-tile disabled${tone}`, title: 'No valid link set' }, kids);
}

/** The button panel: its buttons (else the first screens in the sidebar),
 *  in its columns and style. */
function buttonsPanel(w, views) {
  const params = w.parameters || {};
  const btns = Array.isArray(params.buttons) ? params.buttons : defaultButtons(views);
  if (!btns.length) {
    return customWrap(w, [el('div', { class: 'muted text-sm' }, 'No buttons configured. Edit Home and click ⚙ to add links.')]);
  }
  const cols = String(params.columns || 'auto');
  const style = String(params.style || 'filled');
  const colsClass = /^[1-4]$/.test(cols) ? ` cols-${cols}` : '';
  return customWrap(w, [el('div', { class: `home-buttons-grid style-${style}${colsClass}` }, btns.map(buttonTile).filter(Boolean))]);
}

/** The custom HTML panel, sanitized; its web links open outside. */
function htmlPanel(w) {
  const raw = (w.parameters && typeof w.parameters.html === 'string') ? w.parameters.html : DEFAULT_HTML;
  const htmlBox = el('div', { class: 'home-html-body' });
  htmlBox.appendChild(sanitizeHtml(raw));
  htmlBox.addEventListener('click', (e) => {
    const a = e.target && e.target.closest ? e.target.closest('a[href]') : null;
    if (!a) return;
    const href = a.getAttribute('href') || '';
    if (webLink(href)) {
      e.preventDefault();
      openExternal(href);
    }
  });
  return customWrap(w, [htmlBox]);
}

/** A shell widget, titled `label`. */
function shellWidget(w, label, { cache, doctor }) {
  if (w.widget === 'health') {
    const [healthLabel, healthTone] = (doctor && HEALTH[doctor.health]) || [null, ''];
    const dot = el('span', { class: 'stat-icon' }, el('span', { class: 'doctor-dot ' + ((doctor && doctor.health) || 'unknown') }));
    return statCard(healthLabel, label, healthTone, '#doctor', dot);
  }
  if (w.widget === 'plugins') {
    const glyph = el('span', { class: 'stat-icon' }, icon('plugins', { size: 14 }));
    return statCard(runHere(cache.plugins).length, label, '', '#plugins', glyph);
  }
  if (w.widget === 'buttons') return buttonsPanel(w, cache.contributions.views);
  if (w.widget === 'html') return htmlPanel(w);
  return null;
}

/** A stat fill: a tile, filled in when the plugin answers. */
function statWidget(def, label, query, container, ctx) {
  const { pluginName } = ctx;
  const tile = statCard(null, label, '', null, null);
  container.appendChild(tile);
  api.fill(def.plugin, def.id, query).then((d) => {
    if (!d || d.kind !== 'stat') return;
    const fresh = statCard(d.value, d.caption ? `${label} · ${d.caption}` : label, d.tone || '', safeLink(d.link), null);
    fresh.title = `${label} (${pluginName(def.plugin)})`;
    tile.replaceWith(fresh);
  }).catch((e) => {
    container.replaceChildren(el('div', { class: 'home-widget-err' }, [
      el('div', { class: 'label' }, label),
      widgetFailed(pluginName(def.plugin), e, () => { clear(container); statWidget(def, label, query, container, ctx); }),
    ]));
  });
}

/** A stats fill: a tile per item. */
function statsWidget(def, label, query, container, ctx) {
  const { pluginName } = ctx;
  const inner = el('div', { class: 'home-stats-grid' }, statCard(null, label, '', null, null));
  container.appendChild(inner);
  api.fill(def.plugin, def.id, query).then((d) => {
    const items = (d && d.kind === 'stats' && Array.isArray(d.items)) ? d.items : [];
    if (!items.length) {
      inner.replaceChildren(el('div', { class: 'muted text-sm p-6' }, 'No items yet.'));
      return;
    }
    inner.replaceChildren(...items.map((it) => {
      const glyph = typeof it.icon === 'string' && /^data:image\//i.test(it.icon)
        ? el('span', { class: 'stat-icon' }, el('img', { class: 'type-icon', src: it.icon, alt: '' })) : null;
      const itLabel = String(it.label || '');
      const t = statCard(it.value, it.caption ? `${itLabel} · ${it.caption}` : itLabel, it.tone || '', safeLink(it.link), glyph, true);
      t.title = `${itLabel} (${pluginName(def.plugin)})`;
      return t;
    }));
    ctx.drawn();
  }).catch((e) => {
    container.replaceChildren(widgetFailed(pluginName(def.plugin), e, () => { clear(container); statsWidget(def, label, query, container, ctx); }));
  });
}

/** A list fill: its heading (and what it's for), then its rows. */
function listWidget(w, def, label, query, container, ctx) {
  const { pluginName, timeRange } = ctx;
  const rows = el('div', { class: 'rows home-list-rows' }, el('div', { class: 'muted text-sm' }, 'Loading…'));
  const heading = el('div', { class: 'home-list-head' }, [
    el('h2', {}, label),
    w.parameters && (w.parameters.range || w.parameters.media_type)
      ? el('span', { class: 'muted text-xs' }, [w.parameters.media_type, w.parameters.range].filter(Boolean).join(' · '))
      : (def.uses_time_range && timeRange ? el('span', { class: 'muted text-xs' }, timeRange) : null),
  ]);
  container.appendChild(el('div', { class: 'home-list-wrap' }, [heading, rows]));
  api.fill(def.plugin, def.id, query).then((d) => {
    listRows(rows, (d && d.kind === 'list' && Array.isArray(d.items)) ? d.items : [], ctx);
  }).catch((e) => {
    rows.replaceChildren(widgetFailed(pluginName(def.plugin), e, () => { clear(container); listWidget(w, def, label, query, container, ctx); }));
  });
}

/** Widget `w` (its fill or shell widget `def`; none while its plugin is
 *  away) into `container`. `ctx`: `{ cache, pluginName, dayLabel, typeIcon,
 *  hostFor, scope, doctor, timeRange, drawn }`; `drawn()` once a tile's are in. */
export function renderWidgetContent(w, def, container, ctx) {
  clear(container);
  const label = w.title || (def && def.label) || `${w.plugin}: ${w.widget}`;
  // Unavailable plugin placeholder — kept in place, never silently dropped.
  if (!def) {
    container.appendChild(el('div', { class: 'home-unavailable' }, [
      el('div', { class: 'home-unavailable-title' }, `${ctx.pluginName(w.plugin)} is unavailable`),
      el('div', { class: 'muted text-sm' }, `Widget "${w.widget}" cannot load while its plugin is offline.`),
    ]));
    return;
  }
  if (w.plugin === 'shell') {
    const node = shellWidget(w, label, ctx);
    if (node) { container.appendChild(node); return; }
  }
  const kind = def.content && def.content.kind;
  const query = buildFillQuery(w, def.uses_time_range ? ctx.timeRange : '');
  if (kind === 'stat') statWidget(def, label, query, container, ctx);
  else if (kind === 'stats') statsWidget(def, label, query, container, ctx);
  else if (kind === 'list') listWidget(w, def, label, query, container, ctx);
  else if (kind === 'component') {
    const compParams = {
      ...(w.parameters || {}),
      ...(def.uses_time_range && ctx.timeRange ? { time_range: ctx.timeRange } : {}),
    };
    const node = screen(def.plugin, def.content.ui, ctx.hostFor(def.plugin, ctx.scope, { params: compParams }), ctx.cache.contributions.in_app, { title: label, minHeight: 120 });
    container.appendChild(el('div', { class: 'home-component-wrap' }, node));
  }
}
