// palantarr's UI. Hash-routed, no framework, no build step: each view fetches
// through `api` (same origin, a configured server, or the demo fixtures) and
// renders into #main; the selected row's details go in the inspector.
//
// The shell (router, Doctor light, update nudge, docs viewer, menu, user
// menu, settings, boot) is generic. The views are palantarr's,
// and name no media type: names, labels and images all come from plugins.
//
// This file is the shell's core (routes, branding, the cache, plugins'
// screens and fills, Home, the inspector, boot); each other part is its own
// module in lib/ (portal, nav, item, plugin-details, doctor, palette, docs,
// settings, your-settings, menu), importing back what it shares from here.

import {
  api, brandingLogoUrl, exitDemo, followedViews, getActiveFrontend, getInstanceUrl, isDemo, isDesktop, lastTraceId, mode, onShellHome, openExternal,
  frontendFromAddress, openServer, pluginThemeUrl, sameOriginServer, setActiveFrontend, setInstanceUrl,
  setPublicFrontend, subscribeEvents, webLink,
} from './lib/api.js';
import { clear, el, failed, readOr, toast, typeColour } from './lib/dom.js';
import { every } from './lib/every.js';
import { partFailed, runHere, runsOn } from './lib/followed.js';
import { fillIcons } from './lib/icons.js';
import { createHost } from './lib/host.js';
import { makeScope } from './lib/scope.js';
import { EVERY_TYPE, shelvesOf, withShelves } from './lib/shelves.js';
import { drawSlot as placeSlot } from './lib/slots.js';
import { screen, setScreenSources } from './lib/frame.js';
import { shellStyles, themes } from './lib/themes.js';
import { blink, blinkingLogo } from './lib/logo.js';
import { pinWidgetToHome, renderHomeGrid, teardownHome } from './lib/home.js';
import { listRows, safeLink, statBox } from './lib/home-widgets.js';
import { mergeSettings, settingsStore } from './lib/my-settings.js';
import { failureNotice, readAll, saving } from './lib/failures.js';
import { userStorage } from './lib/user-storage.js';
import { onlyIcons, renderView, renderViewsNav } from './lib/nav.js';
import { showSettings } from './lib/settings.js';
import { finishing, showSetup, showTrouble } from './lib/setup.js';
import { keep as keepSetup } from './lib/setup-flow.js';
import { applyLarge, largeFromAddress, offerLarge, onZoomChange } from './lib/large.js';
import { watchNotOpened } from './lib/not-opened.js';
import { keepOver } from './lib/over.js';
import { markUnchecked, refusedAt, uncheckedFromAddress } from './lib/certificate.js';
import { PROBLEMS } from './lib/setup-find.js';
import { probeServer, readDevice, useLocal } from './lib/device.js';
import { followedServer, syncLine } from './lib/sync.js';
import { showWaiting } from './lib/waiting.js';
import { toldOf } from './lib/own-storage.js';
import { filesHidden } from './lib/taken.js';
import { openDocsModal } from './lib/docs.js';
import { refreshDoctor, renderDoctor } from './lib/doctor.js';
import { mayReadLog, renderLog } from './lib/log.js';
import { renderPlugins, showPlugin } from './lib/plugin-details.js';
import { portalChrome, renderPortal, renderPublicPortal } from './lib/portal.js';
import { renderUserMenu } from './lib/menu.js';
import { renderUsers, showYourSettings } from './lib/your-settings.js';
import { openItem, showEntry, showItem, typeIcon } from './lib/item.js';
import { startSpatialNav } from './lib/spatial.js';

const main = document.getElementById('main');
export const ENV = window.__PALANTARR_ENV__ || {};
fillIcons(document.querySelector('.sidebar'));

const ROUTES = {
  home: renderHome,
  view: renderView,
  plugins: renderPlugins,
  users: renderUsers,
  doctor: renderDoctor,
  log: renderLog,
};

const DEFAULT_BRANDING = {
  app_name: 'palantarr',
  has_custom_logo: false,
  logo_url: null,
  logo_animation: 'hover',
  stored_logo_animation: 'hover',
  default_theme: null,
  app_name_locked: false,
  logo_locked: false,
};

// What the sidebar, the chips and the palette share, refreshed on boot and
// whenever a view fetches it anyway.
export const cache = {
  mediaTypes: [],
  plugins: [],
  calendar: null,
  contributions: { views: [], slots: [], fills: [], docs: [], in_app: [] },
  me: null,
  folded: null,
  savedLibraryFilters: null,
  /** The user's own icons for media types, by id. */
  typeIcons: null,
  /** The libraries whose values the user has out of the sidebar (lib/browse.js). */
  browse: null,
  branding: { ...DEFAULT_BRANDING },
  userTheme: '',
  /** The server this one keeps a copy of (a device's, in the app or not), if it does. */
  keepsCopyOf: null,
  /** The user on the server followed, when its plugins' screens show here:
   *  `{ server, user, permissions, media_types }` (api.followed). */
  followed: null,
};
export const LOGO_ANIMATIONS = [
  ['always', 'Always'],
  ['hover', 'On hover'],
  ['click', 'On click'],
  ['off', 'Off'],
];

export function brandName() {
  return (cache.branding && cache.branding.app_name) || 'palantarr';
}

function setFavicons(href) {
  const links = document.querySelectorAll('link[rel="icon"], link[rel="apple-touch-icon"]');
  if (href) {
    links.forEach((l) => {
      if (!l.dataset.defaultHref) l.dataset.defaultHref = l.getAttribute('href') || '';
      l.setAttribute('href', href);
    });
  } else {
    links.forEach((l) => {
      if (l.dataset.defaultHref) l.setAttribute('href', l.dataset.defaultHref);
    });
  }
}

let logoBound = false;
let logoMount = 0;
export function applyBranding(raw) {
  const b = { ...DEFAULT_BRANDING, ...(raw || {}) };
  cache.branding = b;
  const name = b.app_name || 'palantarr';
  const nameEl = document.getElementById('brand-name') || document.querySelector('.brand-name');
  if (nameEl) nameEl.textContent = name;
  document.title = name;

  const resolvedLogo = b.has_custom_logo && b.logo_url ? brandingLogoUrl(b.logo_url) : null;
  const host = document.getElementById('brand-logo-host');
  if (host) {
    // Only the default logo blinks; reduced motion keeps it still.
    const still = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;
    const anim = b.has_custom_logo || still ? 'off' : (b.logo_animation || 'hover');
    host.dataset.logoAnim = anim;
    const mount = ++logoMount;
    const img = el('img', { id: 'brand-logo', class: 'brand-logo', src: resolvedLogo || 'assets/logo.svg', alt: name, height: 26 });
    if (anim === 'off') host.replaceChildren(img);
    else {
      blinkingLogo(anim, { height: 26, alt: name }).then((svg) => {
        if (mount === logoMount) host.replaceChildren(svg || img);
      });
    }
    if (!logoBound) {
      logoBound = true;
      host.addEventListener('mouseenter', () => host.dataset.logoAnim === 'hover' && blink(host));
      host.addEventListener('click', () => host.dataset.logoAnim === 'click' && blink(host));
    }
  }
  setFavicons(resolvedLogo);
}

export function themeOptions() {
  const builtin = [
    ['system', 'System (auto)'],
    ['light', 'Light'],
    ['dark', 'Dark'],
  ];
  const pluginThemes = themes(cache.contributions.fills, cache.contributions.in_app)
    .map((f) => [`${f.plugin}:${f.id}`, `${f.label} · ${pluginName(f.plugin)}`]);
  return [...builtin, ...pluginThemes];
}

export function applyTheme(userChoice) {
  if (userChoice !== undefined) cache.userTheme = userChoice || '';
  const effective = cache.userTheme || (cache.branding && cache.branding.default_theme) || 'system';
  const existing = document.getElementById('palantarr-plugin-theme');
  if (existing) existing.remove();
  if (effective === 'light' || effective === 'dark') {
    document.documentElement.dataset.theme = effective;
    return;
  }
  delete document.documentElement.dataset.theme;
  if (effective && effective !== 'system' && effective.includes(':')) {
    const [plugin, id] = effective.split(':', 2);
    const fill = themes(cache.contributions.fills, cache.contributions.in_app).find((f) => f.plugin === plugin && f.id === id);
    if (fill) {
      const link = document.createElement('link');
      link.id = 'palantarr-plugin-theme';
      link.rel = 'stylesheet';
      link.href = pluginThemeUrl(fill.plugin, fill.content.stylesheet);
      document.head.appendChild(link);
    }
  }
}

let shellStyleBlobs = [];

/** The shell.style fills' stylesheets, applied (again). One that fails to
 *  load is logged and told; the others still apply. */
export async function applyShellStyles() {
  const fills = shellStyles(cache.contributions.fills, cache.contributions.in_app);
  document.querySelectorAll('link[data-shell-style]').forEach((n) => n.remove());
  for (const url of shellStyleBlobs) URL.revokeObjectURL(url);
  shellStyleBlobs = [];
  for (const fill of fills) {
    const sheet = fill.content.stylesheet;
    let href = '';
    if (sheet.startsWith('app/')) {
      try {
        const res = await api.pluginApp(fill.plugin, 'GET', sheet.slice(4));
        const css = (res && typeof res.css === 'string') ? res.css : '';
        if (!css.trim()) continue;
        href = URL.createObjectURL(new Blob([css], { type: 'text/css' }));
        shellStyleBlobs.push(href);
      } catch (err) {
        console.error(`${fill.plugin}'s style ${sheet} didn't load`, err);
        toast(`${pluginName(fill.plugin)}'s style didn't load: ${(err && err.message) || err}`, true);
        continue;
      }
    } else {
      href = pluginThemeUrl(fill.plugin, sheet);
    }
    const link = document.createElement('link');
    link.rel = 'stylesheet';
    link.dataset.shellStyle = `${fill.plugin}:${fill.id}`;
    link.href = href;
    document.head.appendChild(link);
  }
}

export async function loadUserTheme() {
  const s = await readOr('your theme', mySettings(), {});
  return (s && typeof s.theme === 'string') ? s.theme : '';
}

/** Whether a theme was chosen since the app opened: what's read as it opens may come after. */
let themeChosen = false;

export async function saveUserTheme(themeId) {
  themeChosen = true;
  cache.userTheme = themeId || '';
  applyTheme(cache.userTheme);
  await updateMySettings((s) => { if (cache.userTheme) s.theme = cache.userTheme; else delete s.theme; });
}

// ── Routing ───────────────────────────────────────────────────────────
function activePortalSlug() {
  const hash = (location.hash || '').slice(1).split('?')[0];
  const hashMatch = hash.match(/^f\/([a-z0-9][a-z0-9-]{0,47})$/i);
  if (hashMatch) return hashMatch[1].toLowerCase();
  return null;
}

function activePublicPortalSlug() {
  const pathMatch = (location.pathname || '').match(/^\/p\/([a-z0-9][a-z0-9-]{0,47})\/?$/i);
  if (pathMatch) return pathMatch[1].toLowerCase();
  const hash = (location.hash || '').replace(/^#/, '').split('?')[0];
  const hashMatch = hash.match(/^p\/([a-z0-9][a-z0-9-]{0,47})$/i);
  if (hashMatch) return hashMatch[1].toLowerCase();
  return null;
}

/** Whether `name` is one of the app's routes (not a property every object
 *  has, like `constructor`). */
const isRoute = (name) => Object.hasOwn(ROUTES, name);

export function currentRoute() {
  const r = (location.hash || '#home').slice(1).split('?')[0];
  return isRoute(r) ? r : 'home';
}
function routeParams() {
  return new URLSearchParams((location.hash || '').split('?')[1] || '');
}

// A link is active on its route; an exact one (a media type) only when the
// parameters it names match too, whatever else the URL carries.
export function markActiveNav() {
  const name = currentRoute();
  const params = routeParams();
  document.querySelectorAll('.sidebar nav a').forEach((a) => {
    const [target, query] = a.getAttribute('href').slice(1).split('?');
    const own = [...new URLSearchParams(query || '')];
    a.classList.toggle('active', target === name && (!a.dataset.exact || own.every(([k, v]) => params.get(k) === v)));
  });
}

// What runs once a view is in the page (e.g. Home mounting its grid), by
// view: a view dropped as late never runs it.
const onceShown = new WeakMap();
// The frontend on screen, 'public' or 'custom', standing in for the app's
// branding and contributions (and for a public one, the user): null in the app.
let frontendShown = null;

/** Whether a custom frontend is on screen or the user is locked to one: the
 *  server answers them only what the frontend reaches. */
const inFrontend = () => !!(getActiveFrontend() || (cache.me && cache.me.locked_frontend));

/** Back in the app from a frontend: the instance's branding, and the app's
 *  contributions read again, as steps of the navigation `step` is for. */
async function backToTheApp(step) {
  applyBranding(await step(readOr('branding', api.branding(), null)));
  await step(refreshMediaTypes());
}

// The navigation under way, counted: one that answers after a newer one
// started is dropped.
let navigations = 0;

/** Starts a navigation and answers its `step`: `await step(p)` carries on
 *  with what `p` answers (or throws its failure) while no newer navigation
 *  has started, and otherwise never settles, so a render that answers late
 *  stops there: it paints nothing and applies none of its chrome. */
function startNavigation() {
  const mine = ++navigations;
  const dropped = () => new Promise(() => {});
  return (p) => Promise.resolve(p).then(
    (v) => (mine === navigations ? v : dropped()),
    (e) => { if (mine === navigations) throw e; return dropped(); },
  );
}

/** Puts what `load` answers in the page, "Loading…" until then, and
 *  `couldnt`'s panel if it fails. */
async function paint(load, couldnt) {
  teardownHome();
  hideInspector();
  clear(main).appendChild(el('div', { class: 'loading' }, 'Loading…'));
  try {
    const views = await load();
    clear(main).append(...views);
    views.forEach((v) => { const run = onceShown.get(v); if (run) run(); });
  } catch (e) {
    clear(main).appendChild(couldnt(e));
  }
}

// A frontend is the whole page, not a view in the shell (so not a ROUTES
// entry): no nav, no demo banner, not remembered as where they left off.
export async function route() {
  const step = startNavigation();
  const publicSlug = activePublicPortalSlug();
  if (publicSlug) {
    frontendShown = 'public';
    return paint(async () => [await renderPublicPortal(publicSlug, step)], (e) =>
      el('div', { class: 'card max-w-520', 'data-region': 'card' }, [
        el('h2', {}, 'Public frontend unavailable'),
        failed("It didn't open", e, () => route()),
      ]));
  }
  setPublicFrontend(null);
  // A public frontend stood in an anonymous user for them.
  if (frontendShown === 'public') cache.me = await step(readOr('who you are', api.me(), null));
  const lockedSlug = cache.me && cache.me.locked_frontend;
  const portalSlug = lockedSlug || activePortalSlug();
  if (lockedSlug && activePortalSlug() !== lockedSlug) {
    location.hash = `#f/${lockedSlug}`;
    return;
  }
  if (portalSlug) {
    frontendShown = 'custom';
    return paint(async () => [await renderPortal(portalSlug, step)], (e) => {
      reportClientError(e && e.message, e && e.stack, '#f/' + portalSlug, e && e.traceId);
      portalChrome(null);
      return lockedSlug ? errorPanel(portalSlug, e) : notOpen(portalSlug, e);
    });
  }
  setActiveFrontend(null);
  portalChrome(null);
  const name = currentRoute();
  mine().slot('lastRoute').set(name);
  markActiveNav();
  updateModeBadge();
  return paint(async () => {
    if (frontendShown) {
      await backToTheApp(step);
      frontendShown = null;
    }
    const view = await step(ROUTES[name](routeParams()));
    return isDemo() ? [demoBanner(), view] : [view];
  }, (e) => {
    reportClientError(e && e.message, e && e.stack, '#' + name, e && e.traceId);
    return errorPanel(name, e);
  });
}

export function pageHead(title, sub, actions) {
  return el('div', { class: 'page-head', 'data-region': 'header' }, [
    el('div', {}, [el('h1', {}, title), sub ? el('div', { class: 'sub' }, sub) : null]),
    actions || null,
  ]);
}

function errorPanel(name, e) {
  return el('div', { class: 'card', 'data-region': 'card' }, [
    failed(`Couldn't load ${name}`, e, () => route()),
    el('p', { class: 'muted' }, `Check the ${brandName()} server is running, or open Settings to point at another one.`),
    el('button', { class: 'btn', onclick: () => showSettings() }, 'Open Settings'),
  ]);
}

/** A frontend that didn't open, for someone who may have the whole app. */
function notOpen(slug, e) {
  return el('div', { class: 'card', 'data-region': 'card' }, [
    failed(`\u201c${slug}\u201d didn't open`, e, () => route()),
    el('p', { class: 'muted' }, 'Ask whoever invited you to check it, or try again.'),
    el('a', { class: 'btn', href: '#home' }, 'Open the whole app'),
  ]);
}

function demoBanner() {
  return el('div', { class: 'demo-banner' }, [
    el('span', {}, 'Demo: sample data, no server. What you change lasts until you close this tab.'),
    el('a', { href: '#', onclick: (e) => { e.preventDefault(); exitDemo(); } }, 'Leave the demo'),
  ]);
}

// Forward UI errors to the server's log (a browser console is invisible to
// whoever runs it). Best-effort, never throws.
function reportClientError(message, stack, url, traceId) {
  if (isDemo()) return;
  api.logClientError({
    message: String(message || 'unknown'),
    stack: String(stack || ''),
    url: String(url || location.hash || ''),
    trace_id: String(traceId || lastTraceId() || ''),
  });
}
window.addEventListener('error', (e) => reportClientError(e.message, e.error && e.error.stack, e.filename, e.error && e.error.traceId));
window.addEventListener('unhandledrejection', (e) => {
  const r = e.reason;
  reportClientError((r && r.message) || r, r && r.stack, location.hash, r && r.traceId);
});

/** Whether the badge says how the copy's sync goes. */
let syncShown = false;

function updateModeBadge() {
  const badge = document.getElementById('mode-badge');
  if (!badge) return;
  if (cache.keepsCopyOf) {
    // What the last read of its sync said stays, until the next.
    if (syncShown) return;
    badge.textContent = '● A copy';
    badge.title = `A copy of ${cache.keepsCopyOf} on this device`;
    return;
  }
  const m = mode();
  const labels = { demo: '● Demo data', remote: '● Remote server', desktop: '● Not connected', web: '● This server' };
  badge.textContent = labels[m] || m;
  badge.title = m === 'remote' ? `Connected to ${getInstanceUrl() || location.origin}` : '';
}

/** Says how the copy's sync goes, as its status `s` has it, on the badge. */
export function badgeSync(s) {
  const badge = document.getElementById('mode-badge');
  if (!badge || !cache.keepsCopyOf) return;
  syncShown = true;
  const { tone, text } = syncLine(s);
  const hidden = filesHidden(s);
  badge.textContent = s.sign_in ? '● A copy, signed out' : tone === 'red' || hidden ? '● A copy, not in step' : '● A copy';
  badge.title = [text, hidden].filter(Boolean).join(' ');
}

/** A device keeping a copy of its server: the badge says how the sync goes
 *  (Settings → This device has it in full, with Retry). */
function refreshSyncBadge() {
  const badge = document.getElementById('mode-badge');
  if (!badge || !cache.keepsCopyOf) return;
  api.syncStatus().then(badgeSync, (err) => {
    console.error('The sync\'s status couldn\'t be read', err);
    syncShown = true;
    badge.textContent = '● A copy, not in step';
    badge.title = `The sync's status couldn't be read: ${err.message}`;
  });
}

// ── Media types: a colour each, derived from the id (the core assigns no
// meaning to any of them) ─────────────────────────────────────────────
export function typeName(id) {
  const t = cache.mediaTypes.find((m) => m.id === id);
  return t ? t.name : id;
}
export function typeDot(id) {
  return el('span', { class: 'type-dot', style: `background:${typeColour(id)}`, title: typeName(id) });
}

/** Tells, once, which of the app's reads failed (else the sidebar just
 *  shows empty). */
const bootFailure = failureNotice();
/** Saves to the server, telling the user when one fails. */
export const save = saving(toast);

/** The app's first reads (refreshMediaTypes, at boot): the names of those
 *  that failed. One promise from the start, so what opens before boot has
 *  read waits for it; settled with none where there are none (a frontend,
 *  the connect screen). */
let readDone;
const firstRead = new Promise((resolve) => { readDone = resolve; });
export const appRead = () => firstRead;
/** Boot done: read, and its first screen drawn (which hides the
 *  inspector), so what opens on top of it stays. */
let bootDone;
const booted = new Promise((resolve) => { bootDone = resolve; });
export const appReady = () => booted;

/** Reads the app's media types, plugins, contributions, who the user is and
 *  their settings again: the names of those that failed. */
export async function refreshMediaTypes() {
  const empty = { views: [], sidebar_groups: [], view_groups: {}, slots: [], fills: [], docs: [], in_app: [] };
  const settingsRead = cache.folded && cache.savedLibraryFilters && cache.typeIcons && cache.browse;
  const { values: v, failed } = await readAll({
    'media types': [api.mediaTypes(), []],
    plugins: [api.plugins(), []],
    contributions: [api.contributions(), empty],
    'who you are': [cache.me ? Promise.resolve(cache.me) : api.me(), null],
    'your settings': [settingsRead ? Promise.resolve(null) : mySettings(), null],
  });
  const told = bootFailure(failed);
  if (told) toast(told, true);
  cache.mediaTypes = v['media types'] || [];
  cache.plugins = v.plugins || [];
  cache.contributions = { ...empty, ...(v.contributions || {}) };
  setScreenSources(cache.contributions.connect);
  if (cache.plugins.some((p) => p.runs_on)) cache.followed = await readOr('who you are on your server', api.followed(), cache.followed);
  cache.me = v['who you are'];
  // Unread (the read failed), they're read again next time.
  const s = v['your settings'];
  if (s) {
    cache.folded = s.sidebar_folded && typeof s.sidebar_folded === 'object' ? { ...s.sidebar_folded } : {};
    cache.savedLibraryFilters = Array.isArray(s.saved_library_filters) ? s.saved_library_filters : [];
    cache.typeIcons = onlyIcons(s.type_icons);
    cache.browse = s.sidebar_browse && typeof s.sidebar_browse === 'object' ? s.sidebar_browse : {};
  }
  renderPluginsCount();
  renderViewsNav();
  applyPermissions();
  applyTheme();
  return failed;
}

// ── Plugins' screens: views, and fills in the shell's slots ───────────
// A plugin's screen runs framed (lib/frame.js), or in the app for a trusted
// plugin, with the host API (lib/host.js). Stat and list fills the shell
// draws from the plugin's data.

/** Whose `plugin`'s screen is, as its host is told: the user's here, or
 *  theirs on the server followed that runs it, seeing what it has. */
export function hostSide(plugin) {
  const plugins = () => cache.plugins;
  if (!runsOn(cache.plugins, plugin)) {
    return { user: cache.me, doctor: can('manage_plugins'), known: { mediaTypes: () => cache.mediaTypes, plugins } };
  }
  return {
    user: cache.followed && cache.followed.user,
    known: { mediaTypes: () => typesFor(plugin), plugins },
    there: { views: followedViews, here: (id) => runHere(cache.plugins).some((p) => p.id === id) },
  };
}

/** The media types `plugin`'s views may be for: those here, or on the
 *  server followed that runs it. */
export const typesFor = (plugin) => (runsOn(cache.plugins, plugin) ? (cache.followed && cache.followed.media_types) || [] : cache.mediaTypes);

// A screen's host is held to the scope it's drawn in (lib/scope.js): a view
// for a type, or a fill for an item, gets that type, and its slots are drawn
// from that scope alone. `context` names the item, for an item.* fill.
export const hostFor = (plugin, scope, { context = null, params = {} } = {}) => createHost({
  plugin, mediaType: scope.mediaType, branding: cache.branding, context, params,
  ...hostSide(plugin),
  showEntry,
  showItem: (i) => showItem(i, (cache.mediaTypes.find((t) => t.id === i.media_type) || {}).fields || [], scope),
  openItem: (i) => openItem(i, (cache.mediaTypes.find((t) => t.id === i.media_type) || {}).fields || [], scope),
  shelves: {
    read: async (type) => shelvesOf((await mySettings()).saved_library_filters, type || EVERY_TYPE),
    write: (type, list) => saveShelves(type || EVERY_TYPE, list),
  },
  // A plugin just installed may not be in the cache yet: it's re-read once.
  // Answers whether the plugin was there to show.
  showPlugin: async (id, opts = {}) => {
    let p = cache.plugins.find((x) => x.id === id);
    if (!p) { await refreshMediaTypes(); p = cache.plugins.find((x) => x.id === id); }
    if (p) showPlugin(p, opts);
    return !!p;
  },
  // Home's layout is the shell's to edit: the screen gets back only what it pinned.
  pinToHome: (spec) => pinWidgetToHome({ spec, fills: appScope().fills('home.widget'), mySettings, updateMySettings }),
  slot: (id, ctx) => drawSlot(id, ctx, scope),
  refresh: () => Promise.all([refreshMediaTypes(), refreshDoctor()]),
  refreshStyles: applyShellStyles,
});

/** This browser's storage for the signed-in user. */
export const mine = () => userStorage(cache.me && cache.me.id);

// ── What the user may do (their group's permissions) ──────────────────
export const can = (permission) => !!(cache.me && (cache.me.permissions || []).includes(permission));
/** The same where `plugin` runs: on the server followed, what it lets them do. */
export const canAt = (plugin, permission) => (runsOn(cache.plugins, plugin)
  ? !!(cache.followed && cache.followed.permissions.includes(permission))
  : can(permission));

// Settings: kept by the server for those who may keep them; for a guest,
// in this browser session only.
const SESSION_SETTINGS = 'palantarr.session-settings';
function sessionSettings() {
  try { return JSON.parse(sessionStorage.getItem(SESSION_SETTINGS) || '{}') || {}; } catch { return {}; } // told: storage blocked, so nothing kept
}
async function loadMySettings() {
  if (!cache.me) cache.me = await readOr('who you are', api.me(), null);
  if (isDemo() || can('own_settings')) return (await api.settings()) || {};
  return sessionSettings();
}
async function patchMySettings(patch) {
  if (isDemo() || can('own_settings')) return api.patchSettings(patch);
  const settings = mergeSettings(sessionSettings(), patch);
  try { sessionStorage.setItem(SESSION_SETTINGS, JSON.stringify(settings)); } catch { /* told: storage blocked, so this page only */ }
  return settings;
}
const settingsKept = settingsStore({ load: loadMySettings, patch: patchMySettings });
export const { get: mySettings, update: updateMySettings } = settingsKept;

/** The user's shelves of `type` as `list` has them, saved, and shown in the
 *  sidebar: true, once they are. */
export async function saveShelves(type, list) {
  const s = await updateMySettings((s) => { s.saved_library_filters = withShelves(s.saved_library_filters, type, list); });
  cache.savedLibraryFilters = s.saved_library_filters;
  renderViewsNav();
  return true;
}

/** Their settings changed on the server (an import): read again, and what
 *  they set applied, so the next change starts from them. */
export async function reloadMySettings() {
  settingsKept.forget();
  cache.folded = null;
  cache.savedLibraryFilters = null;
  cache.typeIcons = null;
  cache.browse = null;
  const [, theme] = await Promise.all([refreshMediaTypes(), loadUserTheme()]);
  applyTheme(theme);
  renderUserMenu();
  route();
}

/** Shows or hides what depends on a permission. (Plugins' views and fills
 *  come already filtered by the server.) */
function applyPermissions() {
  const users = document.querySelector('.sidebar nav a[href="#users"]');
  if (users) users.hidden = isDemo() || !can('manage_users');
  const log = document.querySelector('.sidebar nav a[href="#log"]');
  if (log) log.hidden = !mayReadLog();
}

/** The app's root scope: Home's, an untyped view's, an admin page's. A root
 *  hands it, or a narrower one, to all it draws; nothing else reads the
 *  app's fills. */
export const appScope = () => makeScope(cache.contributions.fills);

/** In a tile's place, why fill `f` has nothing to show, with a Retry. */
function unfilled(f, e, scope, context) {
  const card = el('div', { class: 'card stat' }, partFailed(f.label, pluginName(f.plugin), e, () => card.replaceWith(drawFill(f, scope, context))));
  return card;
}

/** One fill of `scope`, drawn: a stat tile, a list card, or the plugin's own
 *  component. `context` names the item, for an item.* slot. */
export function drawFill(f, scope, context = null) {
  const kind = f.content && f.content.kind;
  if (kind === 'component') {
    return el('div', { class: 'fill fill-component' }, screen(f.plugin, f.content.ui, hostFor(f.plugin, scope, { context }), cache.contributions.in_app, { title: f.label, part: true }));
  }
  if (kind === 'stat') {
    const tile = statTile(null, f.label, '', null, null);
    api.fill(f.plugin, f.id, context || undefined).then((d) => {
      if (!d || d.kind !== 'stat') return;
      const fresh = statTile(d.value, d.caption ? `${f.label} · ${d.caption}` : f.label, d.tone || '', safeLink(d.link), null);
      fresh.title = `${f.label} (${pluginName(f.plugin)})`;
      tile.replaceWith(fresh);
    }).catch((e) => tile.replaceWith(unfilled(f, e, scope, context)));
    return tile;
  }
  if (kind === 'stats') {
    // As many tiles as the plugin has now, in the row with the rest.
    const box = el('div', { class: 'fill-stats' }, statTile(null, f.label, '', null, null));
    api.fill(f.plugin, f.id, context || undefined).then((d) => {
      const items = (d && d.kind === 'stats' && Array.isArray(d.items)) ? d.items : [];
      box.replaceChildren(...items.map((it) => {
        const glyph = typeof it.icon === 'string' && /^data:image\//i.test(it.icon)
          ? el('span', { class: 'stat-icon' }, el('img', { class: 'type-icon', src: it.icon, alt: '' })) : null;
        const label = String(it.label || '');
        const tile = statTile(it.value, it.caption ? `${label} · ${it.caption}` : label, it.tone || '', safeLink(it.link), glyph);
        tile.title = `${label} (${pluginName(f.plugin)})`;
        return tile;
      }));
    }).catch((e) => box.replaceWith(unfilled(f, e, scope, context)));
    return box;
  }
  if (kind === 'list') {
    const rows = el('div', { class: 'rows' }, el('div', { class: 'muted text-sm' }, 'Loading…'));
    api.fill(f.plugin, f.id, context || undefined).then((d) => {
      listRows(rows, (d && d.kind === 'list' && Array.isArray(d.items)) ? d.items : [], { dayLabel, typeIcon });
    }).catch((e) => rows.replaceChildren(partFailed(f.label, pluginName(f.plugin), e, () => card.replaceWith(drawFill(f, scope, context)))));
    const card = el('div', { class: 'card fill fill-list' }, [el('h2', {}, f.label), rows]);
    return card;
  }
  return null;
}

function renderPluginsCount() {
  const count = document.getElementById('nav-plugins-count');
  const here = runHere(cache.plugins).length;
  if (count) count.textContent = here ? String(here) : '';
  renderPluginsBadge();
  markActiveNav();
}

function renderPluginsBadge() {
  const badge = document.getElementById('nav-plugins-updates');
  if (!badge) return;
  const f = appScope().fills('plugins.badge').find((x) => x.content && x.content.kind === 'stat');
  if (!f) { badge.hidden = true; return; }
  readOr(f.label || 'the updates badge', api.fill(f.plugin, f.id), null).then((d) => {
    if (!d || d.kind !== 'stat' || !d.value || String(d.value) === '0') {
      badge.hidden = true;
      return;
    }
    badge.textContent = `↑ ${d.value}`;
    badge.title = d.caption || f.label;
    badge.className = 'nav-badge' + (d.tone ? ' ' + d.tone : '');
    badge.hidden = false;
  });
}

// ── Dates ─────────────────────────────────────────────────────────────
const isoDay = (d) => d.toISOString().slice(0, 10);
function daysFromToday(n) {
  const d = new Date();
  d.setUTCHours(0, 0, 0, 0);
  d.setUTCDate(d.getUTCDate() + n);
  return isoDay(d);
}
function dayLabel(day) {
  const d = new Date(day + 'T00:00:00Z');
  const label = d.toLocaleDateString(undefined, { weekday: 'short', day: 'numeric', month: 'short', timeZone: 'UTC' });
  const diff = Math.round((d - new Date(daysFromToday(0) + 'T00:00:00Z')) / 86400000);
  const rel = diff === 0 ? 'Today' : diff === 1 ? 'Tomorrow' : diff === -1 ? 'Yesterday' : null;
  return { label, rel };
}

// Calendar entries render through the shared item sidebar (`lib/item.js`).

export function pluginName(id) {
  const p = cache.plugins.find((x) => x.id === id);
  return p ? p.name : id;
}

export function props(pairs) {
  const dl = el('dl', { class: 'props' });
  for (const [k, v] of pairs) {
    if (v == null || v === '') continue;
    dl.appendChild(el('dt', {}, k));
    dl.appendChild(el('dd', {}, v));
  }
  return dl;
}

// ── Home: the system at a glance ───────────────
// The core's own tiles (its health, its plugins); everything else is
// plugins' (home.widget). A number it couldn't get shows as unknown, never
// as a reassuring 0.
function statTile(value, label, tone, href, glyph) {
  return statBox('card stat', value, label, tone, href, glyph);
}

async function renderHome() {
  await refreshMediaTypes();
  let mount = null;
  const view = await renderHomeGrid({
    cache,
    can,
    scope: appScope(),
    hostFor,
    pluginName,
    dayLabel,
    typeIcon,
    pageHead,
    mySettings,
    updateMySettings,
    setAfterRender: (fn) => { mount = fn; },
  });
  if (mount) onceShown.set(view, mount);
  return view;
}

// ── Items, in the inspector ───────────────────────────────────────────
// What an item carries beyond its title is whatever its plugin declared as
// fields: the inspector shows them knowing none in advance.

/** A shell slot's fills of `scope`, drawn, for a screen that places them
 *  (host.slot): `context`, an item.* slot's item or a tag.* slot's tag, is
 *  each fill's context; an item narrows the scope to it (lib/slots.js). */
export function drawSlot(id, context, scope) {
  return placeSlot(id, context, scope, {
    el,
    inline: (f, within, ctx) => screen(f.plugin, f.content.ui, hostFor(f.plugin, within, { context: ctx }), cache.contributions.in_app, { title: f.label, part: true }),
    block: drawFill,
  });
}

let stopDoctor = null;

// A long-open tab keeps running the JS it loaded, whatever the cache headers
// say: compare the build it booted with against the server's, and offer a
// reload once when they differ.
export const BOOT_VERSION = ENV.version || '';
let updateNudged = false;
async function checkForUpdate() {
  if (updateNudged || isDemo() || !BOOT_VERSION || BOOT_VERSION === 'local') return;
  let live;
  try { live = (await api.health()).version; } catch (e) {
    console.warn("Couldn't look for a new version:", e);
    return;
  }
  if (live && live !== BOOT_VERSION) { updateNudged = true; showUpdateBanner(); }
}
function showUpdateBanner() {
  showBanner(`A new version of ${brandName()} is available: `, { label: 'Reload', title: 'Reload to get the new version', press: () => location.reload() });
}

/** One bar over the app, with one thing to do: another's first, it waits. */
function showBanner(text, { label, title, press }, dismissed = () => {}) {
  if (document.getElementById('update-banner')) return false;
  const bar = el('div', { id: 'update-banner', class: 'update-banner', role: 'status' }, [
    el('span', {}, text),
    el('button', { type: 'button', class: 'update-banner-cta', title, onclick: press }, label),
    el('button', { type: 'button', class: 'update-banner-x', title: 'Dismiss', 'aria-label': 'Dismiss', onclick: () => { bar.remove(); dismissed(); } }, '✕'),
  ]);
  document.body.appendChild(bar);
  return true;
}

// Copies of the user's data not reaching their own storage, once a visit;
// and that they've none and could, once ever.
const COPIES_TOLD = 'own_copies_told';
async function tellOfCopies() {
  if (isDemo() || inFrontend() || !can('own_settings')) return;
  try {
    const told = toldOf(await api.storageTrouble());
    if (!told || (told.kind === 'uncopied' && (await mySettings())[COPIES_TOLD])) return;
    const seen = () => told.kind === 'uncopied' && updateMySettings((s) => { s[COPIES_TOLD] = true; }).catch((e) => console.error("Couldn't keep that it was said:", e));
    const press = () => { document.getElementById('update-banner').remove(); seen(); showYourSettings(); };
    showBanner(`${told.text} `, { label: 'Your settings', title: 'Open Your settings', press }, seen);
  } catch (e) { console.error("Couldn't ask how the copies of your data go:", e); }
}

let unsubscribeEvents = null;
let liveRefreshTimer = null;

function startPolling() {
  // In a frontend the Doctor is the full app's, not the frontend's to read.
  const poll = () => {
    if (!inFrontend()) refreshDoctor();
    checkForUpdate();
    refreshSyncBadge();
  };
  poll();
  if (stopDoctor) stopDoctor();
  stopDoctor = every(45000, poll);
  tellOfCopies();
  if (unsubscribeEvents) unsubscribeEvents();
  unsubscribeEvents = subscribeEvents((ev) => {
    window.dispatchEvent(new CustomEvent('palantarr:event', { detail: ev }));
    // Keep Doctor/Jobs view live when scheduled jobs finish.
    if (currentRoute() === 'doctor' && typeof ev.kind === 'string' && ev.kind.startsWith('job.')) {
      clearTimeout(liveRefreshTimer);
      liveRefreshTimer = setTimeout(() => { if (currentRoute() === 'doctor') route(); }, 300);
    }
  });
}

// ── Inspector ─────────────────────────────────────────────────────────
export function openInspector(title, children) {
  document.getElementById('inspector-title').textContent = title;
  clear(document.getElementById('inspector-body')).append(...children.filter(Boolean));
  document.body.classList.add('with-inspector');
}
function hideInspector() {
  document.body.classList.remove('with-inspector');
  main.querySelectorAll('.row.selected').forEach((r) => r.classList.remove('selected'));
}
/** The user closing it: also drop the selection from the URL. */
export function closeInspector() {
  hideInspector();
  const params = routeParams();
  if (params.has('open')) {
    params.delete('open');
    const qs = params.toString();
    history.replaceState(null, '', '#' + currentRoute() + (qs ? '?' + qs : ''));
  }
}
document.getElementById('inspector-close').addEventListener('click', closeInspector);

// ── ⌘K palette ────────────────────────────────────────────────────────
// Two parts: places (the app's own, and plugins' views), matched here; and
// what the merged search finds, asked as you type: the same call the
// search-results view makes, so the two can't disagree. "View all results"
// is always last, opening the view that declares `search_results`.

// ── Boot ──────────────────────────────────────────────────────────────
// Demo, or a configured server, or a server at our own origin: straight in.
// Otherwise (desktop app or static host with no server yet): ask for one.
export async function boot() {
  showWaiting();
  // Arrows, Back and a pad move around every screen; Back with nowhere to
  // go back to is Home.
  startSpatialNav(window, () => { if (history.length > 1) history.back(); else location.hash = '#home'; }, offerLarge);
  frontendFromAddress();
  largeFromAddress();
  uncheckedFromAddress();
  applyLarge(false);
  onZoomChange(() => applyLarge());
  if (isDesktop()) watchNotOpened();
  keepOver();
  const stamp = document.getElementById('version-stamp');
  if (stamp && ENV.version) stamp.textContent = ENV.version;
  // Unauthenticated public frontend (`/p/<slug>` or `#p/<slug>`): boot directly
  // without calling `/api/v1/me`, `/api/v1/settings`, `/api/v1/doctor`, or SSE.
  if (activePublicPortalSlug()) {
    window.addEventListener('hashchange', route);
    return route().finally(bootDone);
  }
  // Inside the app, at its home: what this device is, asked on first
  // start (and when choosing again); a client opens its server's page.
  if (onShellHome() && !isDemo()) {
    const choosing = new URLSearchParams(location.search).has('choose');
    let device;
    try {
      device = await readDevice();
    } catch (err) {
      console.error('The app didn\'t say what this device is', err);
      return trouble(null, `The app didn't say what this device is: ${err.message}`);
    }
    useLocal(device);
    if (choosing || !device.mode || finishing()) return setUp(device);
    keepSetup(null);
    if (device.mode === 'client' && !device.keep_copy) {
      return openIts(device);
    }
    if (!device.local) return trouble(device, device.problem || "This device's server isn't running.");
    if (device.keep_copy) cache.keepsCopyOf = device.server;
    if (device.trust?.unchecked) markUnchecked(new URL(device.server).host);
    if (device.profile && !location.hash) location.hash = `#f/${device.profile}`;
  }
  // Fast boot: load branding immediately when a server is reachable.
  const canReach = isDemo() || !!getInstanceUrl() || (await sameOriginServer());
  if (canReach) {
    readOr('branding', api.branding(), null).then((b) => { if (b) { applyBranding(b); applyTheme(cache.userTheme); } });
    return finishBoot();
  }
  showConnect();
}

async function finishBoot() {
  window.addEventListener('hashchange', route);
  // Who they are first: one locked to a frontend reads only what it reaches.
  cache.me = await readOr('who you are', api.me(), null);
  const opening = location.hash ? Promise.resolve() : readOr('your settings', mySettings(), {}).then((s) => {
    // Their chosen start page, else where they left off, else Home.
    const last = mine().slot('lastRoute').get();
    const pick = [s && s.start_page, last].find((r) => r && isRoute(r) && r !== 'view');
    if (!location.hash) location.hash = '#' + (pick || 'home');
  });
  const following = followedServer().then((server) => {
    cache.keepsCopyOf = cache.keepsCopyOf || server;
    updateModeBadge();
    refreshSyncBadge();
  });
  const themeReady = loadUserTheme().then((t) => { if (!themeChosen) cache.userTheme = t; });
  const reading = inFrontend() ? Promise.resolve([]) : refreshMediaTypes();
  reading.then(readDone, (err) => { console.error('The app\'s first reads failed', err); readDone(['who you are']); });
  Promise.all([opening, reading, following, themeReady]).finally(() => {
    applyTheme(cache.userTheme);
    applyShellStyles();
    route().finally(bootDone);
  });
  startPolling();
  renderUserMenu();
}

/** Instead of the app: its setup, or why it didn't open. */
function setUp(device) {
  readDone([]);
  bootDone();
  showSetup(main, device, brandName());
}
/** A client's server, its own page; or why not, what its certificate is
 *  asked about in setup. */
async function openIts(device) {
  let found;
  try { found = await probeServer(device.server, device.trust || {}); } catch (err) {
    console.error(`The app couldn't look for ${device.server}`, err);
    return trouble(device, `The app couldn't look for ${device.server}: ${err.message}`);
  }
  if (found.answer === 'certificate') {
    keepSetup(refusedAt(device, found.shown));
    return setUp(device);
  }
  if (['palantarr', 'login', 'other'].includes(found.answer)) return openServer(device.server, { profile: device.profile, trust: device.trust });
  const why = PROBLEMS[found.answer] || PROBLEMS.nothing;
  return trouble(device, `${why.what(new URL(device.server).host)} ${why.todo}`);
}
function trouble(device, why) {
  readDone([]);
  bootDone();
  showTrouble(main, device, brandName(), why);
}

/** No server to show, in a browser: a server's address. */
function showConnect() {
  readDone([]);
  bootDone();
  updateModeBadge();
  const name = brandName();
  const docs = el('p', { class: 'muted' }, ['No server yet? ', el('a', { href: '?demo=1', class: 'link' }, 'Look around the demo'), ', or see how to run one in the ',
    el('a', { href: '#', class: 'link', onclick: (e) => { e.preventDefault(); openDocsModal('administering/deployment-modes.md'); } }, 'documentation'), '.']);
  const input = el('input', { type: 'url', class: 'field-input flex-1', placeholder: 'https://palantarr.example' });
  const connect = () => { if (input.value.trim()) { setInstanceUrl(input.value); location.reload(); } };
  input.addEventListener('keydown', (e) => { if (e.key === 'Enter') connect(); });
  clear(main).appendChild(el('div', { class: 'card max-w-520', 'data-region': 'card' }, [
    el('h2', {}, `Connect to a ${name} server`),
    el('p', { class: 'muted' }, `This is the ${name} app. It shows what your server and its plugins know: point it at yours.`),
    el('div', { class: 'flex gap-8 my-12' }, [input, el('button', { class: 'btn btn-primary', onclick: connect }, 'Connect')]),
    docs,
  ]));
  input.focus();
}

boot();
