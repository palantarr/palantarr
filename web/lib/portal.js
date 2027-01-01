// A custom frontend's page (`/f/<slug>`, `#f/<slug>`) and a public one
// (`/p/<slug>`, `#p/<slug>`): its branded header, a tab per view, and
// search when it allows it.

import { api, brandingLogoUrl, setActiveFrontend, setPublicFrontend, shellHome } from './api.js';
import { clear, el, failed, itemRow, readOr } from './dom.js';
import { screen } from './frame.js';
import { appScope, applyBranding, applyTheme, cache, drawFill, drawSlot, hostFor, typeName } from '../app.js';
import { showItem } from './item.js';
import { applyLarge } from './large.js';
import { showThisDevice } from './settings.js';
import { showYourSettings } from './your-settings.js';

/** Renders a dedicated custom frontend (`/f/<slug>` or `#f/<slug>`) using the
 *  server's `GET /api/v1/frontends/{slug}/bootstrap` payload, read as a
 *  `step` of its navigation (app.js's `route`). */
export async function renderPortal(slug, step) {
  setActiveFrontend(slug);
  const [boot, types] = await step(Promise.all([
    api.frontendBootstrap(slug),
    readOr('media types', api.mediaTypes(), []),
  ]));
  cache.mediaTypes = types || [];
  portalContributions(boot);
  portalChrome(boot);
  applyBranding(boot.branding);
  applyTheme(boot.theme || cache.userTheme);

  const searchInput = boot.allow_search
    ? el('input', { type: 'search', class: 'field-input max-w-260', placeholder: 'Search…' })
    : null;
  const searchResultsBox = el('div', {});

  // Only the latest search's answer is shown.
  let asked = 0;
  const renderSearch = async (q) => {
    asked += 1;
    const mine = asked;
    const query = String(q || '').trim();
    if (!query) { clear(searchResultsBox); return; }
    clear(searchResultsBox).appendChild(el('div', { class: 'muted mb-12' }, 'Searching…'));
    try {
      const res = await api.search(query);
      if (mine !== asked) return;
      const items = (res && res.results) || [];
      if (!items.length) {
        clear(searchResultsBox).appendChild(el('div', { class: 'notice' }, `No results for "${query}".`));
        return;
      }
      const rows = items.map((r) => itemRow(r, {
        meta: typeName(r.media_type),
        open: () => showItem(r, (cache.mediaTypes.find((t) => t.id === r.media_type) || {}).fields || []),
        action: drawSlot('item.row_action', {
          plugin: r.plugin, media_type: r.media_type, item_id: r.id, title: r.title, image: r.image || null, in_library: !!r.in_library, external_ids: r.external_ids, fields: r.fields || {},
        }, appScope()),
      }));
      clear(searchResultsBox).appendChild(el('div', { class: 'card mb-16', 'data-region': 'card' }, [
        el('div', { class: 'group-head mt-0' }, [el('span', {}, `Search results (${items.length})`), el('button', { type: 'button', class: 'btn btn-xs', onclick: () => { searchInput.value = ''; renderSearch(''); } }, 'Clear')]),
        el('div', { class: 'rows' }, rows),
      ]));
    } catch (e) {
      if (mine === asked) clear(searchResultsBox).appendChild(failed("Couldn't search", e, () => renderSearch(query)));
    }
  };
  if (searchInput) {
    let st = null;
    searchInput.addEventListener('input', () => { clearTimeout(st); st = setTimeout(() => renderSearch(searchInput.value), 300); });
    searchInput.addEventListener('keydown', (e) => { if (e.key === 'Enter') { clearTimeout(st); renderSearch(searchInput.value); } });
  }

  const isLocked = !!(cache.me && cache.me.locked_frontend);
  return portalPage(boot, {
    above: searchResultsBox,
    search: searchInput,
    empty: 'No views or widgets are configured on this frontend yet.',
    right: [
      !isLocked ? el('a', { class: 'btn btn-xs', href: '#home' }, 'Full app') : null,
      shellHome() ? el('button', { type: 'button', class: 'btn btn-xs', onclick: showThisDevice }, 'This device') : null,
      cache.me ? el('button', { type: 'button', class: 'btn btn-xs', onclick: () => showYourSettings() }, cache.me.name || cache.me.id) : null,
    ],
  });
}

/** Renders an opt-in unauthenticated public frontend (`/p/<slug>` or `#p/<slug>`)
 *  via `GET /api/v1/public/frontends/{slug}/bootstrap`, read as a `step` of
 *  its navigation, with minimal chrome (no Sign-out, Settings, or Admin
 *  links) and zero calls to `/api/v1/me`. */
export async function renderPublicPortal(slug, step) {
  setActiveFrontend(null);
  setPublicFrontend(slug);
  const boot = await step(api.publicFrontendBootstrap(slug));
  cache.me = { id: 'anonymous', name: 'Anonymous', signed_in: false, group: 'anonymous', permissions: ['browse'] };
  cache.mediaTypes = [];
  portalContributions(boot);
  portalChrome({ ...boot, hide_sidebar: true });
  applyBranding(boot.branding);
  applyTheme(boot.theme || '');
  return portalPage(boot, {
    empty: 'No views or widgets are configured on this public frontend.',
    right: [el('span', { class: 'tag' }, 'Public · Read-only')],
  });
}

/** The page's chrome for a frontend's bootstrap, or the app's own with none:
 *  the sidebar hidden, and large type for a TV (unless its user said
 *  otherwise on this device). */
export function portalChrome(boot) {
  document.body.classList.toggle('portal-mode', !!boot && boot.hide_sidebar !== false);
  applyLarge(!!(boot && boot.large));
}

/** What a frontend's bootstrap contributes: its views, fills, viewers and in-app screens. */
function portalContributions(boot) {
  cache.contributions = {
    views: boot.views || [],
    fills: boot.fills || [],
    viewers: boot.viewers || [],
    in_app: boot.in_app || [],
    slots: [],
    docs: [],
  };
}

/** A frontend's page: its branded header with a tab per view (and the
 *  widgets' overview), `search` and `right` in it, and the body with
 *  `above` over the tab shown, or `empty` when it has nothing. */
function portalPage(boot, { above = null, search = null, empty, right }) {
  const views = boot.views || [];
  const widgets = boot.widgets || [];
  let activeTab = views.length ? `view:${views[0].plugin}:${views[0].id}` : 'widgets';

  const wrap = el('div', { class: 'portal-shell' });
  const content = el('div', { class: 'page-body' });

  const drawBody = () => {
    clear(content);
    if (above) content.appendChild(above);
    if (widgets.length && (activeTab === 'widgets' || !views.length)) {
      const grid = el('div', { class: 'portal-widgets' });
      for (const w of widgets) {
        const fill = appScope().fills('home.widget').find((f) => f.plugin === w.plugin && f.id === w.widget);
        const span = Math.min(Math.max(Number(w.w) || 6, 2), 12);
        const tile = el('div', { class: 'card', 'data-region': 'tile', style: `grid-column:span ${span}` }, [
          el('h2', {}, fill ? fill.label : `${w.plugin}: ${w.widget}`),
          fill ? drawFill(fill, appScope()) : el('div', { class: 'muted' }, 'Widget unavailable'),
        ]);
        grid.appendChild(tile);
      }
      content.appendChild(grid);
    }
    const chosen = views.find((v) => `view:${v.plugin}:${v.id}` === activeTab) || views[0];
    if (chosen && activeTab !== 'widgets') {
      content.appendChild(screen(chosen.plugin, chosen.ui, hostFor(chosen.plugin, appScope()), boot.in_app, { focus: true }));
    } else if (!views.length && !widgets.length) {
      content.appendChild(el('div', { class: 'empty-state' }, [el('h3', {}, boot.name), el('div', {}, empty)]));
    }
  };

  const tabItems = [
    ...views.map((v) => [`view:${v.plugin}:${v.id}`, v.label]),
    ...(widgets.length && views.length ? [['widgets', 'Overview']] : []),
  ];
  const tabsEl = tabItems.length > 1
    ? el('div', { class: 'portal-tabs' }, tabItems.map(([id, label]) => el('button', {
      type: 'button',
      class: activeTab === id ? 'btn btn-xs btn-primary' : 'btn btn-xs',
      onclick: () => {
        activeTab = id;
        tabsEl.querySelectorAll('button').forEach((b, idx) => { b.className = tabItems[idx][0] === activeTab ? 'btn btn-xs btn-primary' : 'btn btn-xs'; });
        drawBody();
      },
    }, label)))
    : null;

  const logoSrc = boot.branding && boot.branding.has_custom_logo && boot.branding.logo_url
    ? brandingLogoUrl(boot.branding.logo_url) : 'assets/logo.svg';
  const header = el('header', { class: 'portal-header', 'data-region': 'header' }, [
    el('div', { class: 'portal-brand' }, [
      el('img', { src: logoSrc, alt: boot.branding.app_name || boot.name }),
      el('span', {}, boot.branding.app_name || boot.name),
    ]),
    tabsEl,
    search,
    el('div', { class: 'portal-right' }, right),
  ]);

  drawBody();
  wrap.append(header, content);
  return wrap;
}
