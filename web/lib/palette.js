// The quick-jump palette (Ctrl K / ⌘K).

import { api, isDemo } from './api.js';
import { clear, el } from './dom.js';
import { appReady, cache, can, closeInspector, pluginName, typeDot, typesFor } from '../app.js';
import { openDocsModal } from './docs.js';
import { showItem } from './item.js';
import { mayReadLog } from './log.js';
import { viewTypes } from './offers.js';
import { showSettings } from './settings.js';
import { showYourSettings } from './your-settings.js';

/** The view that shows search results, if any plugin offers one. */
function searchResultsView() {
  return cache.contributions.views.find((v) => v.search_results);
}

/** The palette's search results for `q`: the merged search, in its order. */
async function paletteSearch(q) {
  const found = await api.search(q);
  return (found.results || []).slice(0, 8);
}

export async function openPalette() {
  if (document.getElementById('palette')) return;
  const listed = cache.contributions.views.filter((v) => !v.unlisted);
  const places = [
    { label: 'Home', kind: 'Go to', run: () => { location.hash = '#home'; } },
    { label: 'Plugins', kind: 'Go to', run: () => { location.hash = '#plugins'; } },
    { label: 'Doctor', kind: 'Go to', run: () => { location.hash = '#doctor'; } },
    ...(mayReadLog() ? [{ label: 'Log', kind: 'Go to', run: () => { location.hash = '#log'; } }] : []),
    { label: 'Documentation', kind: 'Open', run: () => openDocsModal() },
    { label: 'Settings', kind: 'Open', run: () => showSettings() },
    { label: 'Your settings', kind: 'Open', run: () => showYourSettings() },
    ...(can('manage_users') && !isDemo() ? [{ label: 'Users', kind: 'Go to', run: () => { location.hash = '#users'; } }] : []),
    ...listed.filter((v) => v.by_media_type).flatMap((v) => viewTypes(v, typesFor(v.plugin)).map((t) => ({
      label: t.name, kind: v.label, dot: t.id, run: () => { location.hash = `#view?${new URLSearchParams({ plugin: v.plugin, id: v.id, type: t.id })}`; },
    }))),
    ...listed.map((v) => ({ label: v.label, kind: pluginName(v.plugin), run: () => { location.hash = `#view?${new URLSearchParams({ plugin: v.plugin, id: v.id })}`; } })),
  ];
  const resultsView = searchResultsView();

  let active = 0;
  let shown = [];
  let results = [];
  let searched = '';
  let failure = '';
  let searching = false;
  let asked = 0;
  let timer = null;
  const input = el('input', { placeholder: 'Search, or go to…', 'aria-label': 'Search' });
  const list = el('div', { class: 'palette-list' });
  const overlay = el('dialog', { class: 'palette-overlay', id: 'palette', role: 'presentation', open: true, onclick: (e) => { if (e.target === overlay) close(); } },
    el('div', { class: 'palette' }, [input, list]));
  function close() { clearTimeout(timer); overlay.remove(); }
  function run(item) { close(); item.run(); }

  function search() {
    const q = input.value.trim();
    clearTimeout(timer);
    if (!q) { results = []; searched = ''; failure = ''; searching = false; return; }
    searching = true;
    const mine = ++asked;
    timer = setTimeout(async () => {
      let found = [];
      let failed = '';
      try { found = await paletteSearch(q); } catch (e) { failed = `Search failed: ${(e && e.message) || e}`; }
      if (mine !== asked) return;
      results = found;
      failure = failed;
      searched = q;
      searching = false;
      draw();
    }, 200);
  }

  function draw() {
    const q = input.value.trim();
    const needle = q.toLowerCase();
    const matchedPlaces = (needle ? places.filter((i) => i.label.toLowerCase().includes(needle)) : places).slice(0, needle ? 8 : 40);
    const found = q && searched === q ? results.map((r) => ({
      label: r.title + (r.subtitle ? ' · ' + r.subtitle : ''), kind: (cache.mediaTypes.find((t) => t.id === r.media_type) || { name: r.media_type }).name,
      // Opened once the app has booted: a panel drawn before has no declared
      // fields and no viewers, and boot's first screen would hide it.
      dot: r.media_type, run: async () => {
        await appReady();
        showItem(r, (cache.mediaTypes.find((t) => t.id === r.media_type) || {}).fields || []);
      },
    })) : [];
    const viewAll = q && resultsView ? [{
      label: `View all results for “${q}”`, kind: '', all: true,
      run: () => { location.hash = `#view?${new URLSearchParams({ plugin: resultsView.plugin, id: resultsView.id, q })}`; },
    }] : [];
    shown = [...matchedPlaces, ...found, ...viewAll];
    active = Math.min(active, Math.max(0, shown.length - 1));
    clear(list);
    const row = (item) => {
      const i = shown.indexOf(item);
      // A button the search field's arrows choose, so Tab stays in the field.
      return el('button', {
        type: 'button',
        tabindex: '-1',
        class: 'palette-item' + (item.all ? ' palette-all' : '') + (i === active ? ' active' : ''),
        onmousemove: () => { if (active !== i) { active = i; draw(); } },
        onclick: () => run(item),
      }, [item.dot ? typeDot(item.dot) : el('span', { class: 'type-dot' }), el('span', {}, item.label), el('span', { class: 'palette-kind' }, item.kind)]);
    };
    if (matchedPlaces.length) {
      if (q) list.appendChild(el('div', { class: 'palette-section' }, 'Go to'));
      matchedPlaces.forEach((p) => list.appendChild(row(p)));
    }
    if (q) {
      list.appendChild(el('div', { class: 'palette-section' }, searching ? 'Searching…' : 'Results'));
      if (found.length) found.forEach((f) => list.appendChild(row(f)));
      else if (!searching) list.appendChild(el('div', { class: 'palette-empty' }, failure || 'Nothing found'));
    }
    viewAll.forEach((v) => list.appendChild(row(v)));
    list.querySelector('.palette-item.active')?.scrollIntoView({ block: 'nearest' });
  }
  input.addEventListener('input', () => { active = 0; search(); draw(); });
  input.addEventListener('keydown', (e) => {
    if (e.key === 'ArrowDown') { active = Math.min(active + 1, shown.length - 1); draw(); e.preventDefault(); }
    else if (e.key === 'ArrowUp') { active = Math.max(active - 1, 0); draw(); e.preventDefault(); }
    else if (e.key === 'Enter' && shown[active]) run(shown[active]);
    else if (e.key === 'Escape') { e.stopPropagation(); close(); }
  });
  document.body.appendChild(overlay);
  draw();
  input.focus();
}

export const isMac = /mac/i.test(navigator.platform || navigator.userAgent);
document.getElementById('search-kbd').textContent = isMac ? '⌘K' : 'Ctrl K';
document.getElementById('search-btn').addEventListener('click', openPalette);
document.addEventListener('keydown', (e) => {
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') { e.preventDefault(); openPalette(); }
  else if (e.key === 'Escape' && !document.querySelector('.palette-overlay, .dc-overlay')) closeInspector();
});
