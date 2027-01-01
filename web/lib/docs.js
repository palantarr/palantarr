// The docs viewer: palantarr's docs (docs/README.md's groups) and the
// installed plugins' guides, in a modal with a tab per group.

import { api, isDemo, mode, openExternal, pluginDocUrl, webLink } from './api.js';
import { copyText, el, readOr } from './dom.js';
import { failed } from './el.js';
import { renderMarkdown } from './markdown.js';
import { setScreenSources } from './frame.js';
import { openModal } from './modal.js';
import { cache, can } from '../app.js';

// ── Documentation viewer ─────────────────────────────────
// The docs ride in the bundle (assets/docs/, copied from docs/ by every
// build), so they always match the running version. The index is the docs
// hub itself: each `## Group` heading and the `- [Name](file.md) - blurb`
// lines under it. No list to keep in step here.
const _docs = new Map();
async function fetchDoc(file) {
  if (_docs.has(file)) return _docs.get(file);
  const r = await fetch(`assets/docs/${file}`, { cache: 'no-cache' });
  if (!r.ok) throw new Error(`HTTP ${r.status}`);
  // A file the build lacks is answered with the app's own page.
  if (/^text\/html\b/i.test(r.headers.get('content-type') || '')) throw new Error('not in this build');
  const text = await r.text();
  _docs.set(file, text);
  return text;
}

async function docGroups() {
  const hub = await fetchDoc('README.md');
  const groups = [];
  let group = null;
  for (const line of hub.split('\n')) {
    const h = line.match(/^##\s+(.+)/);
    if (h) { group = { group: h[1].trim(), docs: [] }; groups.push(group); continue; }
    const m = group && line.match(/^(\s*)[-*]\s+\[([^\]]+)\]\(([^)#]+\.md)\)\s*(?:[-–—:]\s*(.*))?$/);
    if (m) {
      const doc = { name: m[2], file: m[3].replace(/^\.\//, ''), blurb: (m[4] || '').trim(), children: [] };
      if (m[1].length > 0 && group.docs.length) group.docs[group.docs.length - 1].children.push(doc);
      else group.docs.push(doc);
    }
  }
  return [{ group: 'Start', docs: [{ name: 'Overview', file: 'README.md', blurb: 'What palantarr is, and the map of these docs.', children: [] }] },
    ...groups.filter((g) => g.docs.length)];
}

function docKey(doc) {
  return doc.plugin ? `plugin:${doc.plugin}/${doc.path}` : doc.file;
}

const USER_DOC_GROUPS = new Set(['start', 'operating', 'project']);

function installedPluginDocs(section) {
  const raw = (cache.contributions && cache.contributions.docs) || [];
  if (!raw.length) return [];
  const nameOf = (id) => (cache.plugins.find((p) => p.id === id) || {}).name || id;
  const byPlugin = new Map();
  for (const d of raw) {
    if ((d.section || 'administering') !== section) continue;
    if (!byPlugin.has(d.plugin)) byPlugin.set(d.plugin, []);
    byPlugin.get(d.plugin).push({
      plugin: d.plugin,
      path: d.path,
      name: d.label,
      blurb: d.blurb || '',
      section,
    });
  }
  const ids = [...byPlugin.keys()].sort((a, b) => nameOf(a).localeCompare(nameOf(b)));
  return ids.flatMap((id) => byPlugin.get(id));
}

/** If docs are opened before boot finishes populating contributions, fetch
 *  them so installed plugin guides appear in the submenus. */
async function ensureContributions() {
  if (cache.plugins.length || (cache.contributions && cache.contributions.docs && cache.contributions.docs.length)) return;
  const read = await readOr("the plugins' own guides", Promise.all([api.contributions(), api.plugins()]), null);
  if (!read) return;
  const [c, p] = read;
  if (c) cache.contributions = { views: [], slots: [], fills: [], docs: [], in_app: [], ...c };
  if (Array.isArray(p)) cache.plugins = p;
  setScreenSources((cache.contributions || {}).connect);
}

/** A doc's entry in the docs nav: its button, and with `children` a
 *  foldable list of them. Each button is kept in `buttons` by its key, and
 *  each child's way to open its parent in `openParentOf`. */
function navEntry(doc, children, { load, buttons, openParentOf }) {
  if (!children.length) {
    const b = el('button', { type: 'button', onclick: () => load(doc) }, [el('span', { class: 'doc-name' }, doc.name)]);
    buttons.set(docKey(doc), b);
    return [b];
  }
  let open = true;
  const sub = el('div', { class: 'docs-nav-sub', hidden: false });
  const chevron = el('button', {
    type: 'button',
    class: 'docs-nav-chevron',
    title: `Toggle ${doc.name} guides`,
    'aria-expanded': 'true',
    onclick: () => setOpen(!open),
  }, '▾');
  const setOpen = (next) => {
    open = Boolean(next);
    sub.hidden = !open;
    chevron.textContent = open ? '▾' : '▸';
    chevron.setAttribute('aria-expanded', open ? 'true' : 'false');
  };
  for (const child of children) {
    const cb = el('button', { type: 'button', class: 'docs-nav-sub-item', onclick: () => load(child) }, [
      el('span', { class: 'doc-name' }, child.name),
    ]);
    const ckey = docKey(child);
    buttons.set(ckey, cb);
    openParentOf.set(ckey, setOpen);
    sub.appendChild(cb);
  }
  const b = el('button', { type: 'button', class: 'docs-nav-main', onclick: () => load(doc) }, [
    el('span', { class: 'doc-name' }, doc.name),
  ]);
  buttons.set(docKey(doc), b);
  return [el('div', { class: 'docs-nav-row' }, [b, chevron]), sub];
}

export async function openDocsModal(initialFile) {
  const view = el('article', { class: 'docs-view' });
  const nav = el('div', { class: 'docs-nav' });
  const close = openModal('docs', el('div', { class: 'docs-modal' }, [
    el('div', { class: 'docs-head' }, [
      el('h3', {}, el('button', { type: 'button', class: 'docs-home-link', title: 'Docs home', onclick: () => showIndex() }, '📖 Documentation')),
      el('button', { class: 'icon-btn', title: 'Close', 'aria-label': 'Close', onclick: () => close() }, '✕'),
    ]),
    el('div', { class: 'docs-body' }, [nav, el('div', { class: 'docs-content' }, view)]),
  ]));

  await ensureContributions();
  let allGroups;
  try { allGroups = await docGroups(); } catch (e) {
    view.replaceChildren(el('div', { class: 'docs-error' }, `The documentation isn't in this build (${e.message}).`));
    return;
  }
  const admin = isDemo() || mode() === 'desktop' || can('manage_plugins');
  const groups = admin ? allGroups : allGroups.filter((g) => USER_DOC_GROUPS.has(g.group.toLowerCase()));
  const operatingPluginDocs = installedPluginDocs('operating');
  const adminPluginDocs = admin ? installedPluginDocs('administering') : [];
  const childrenOf = (doc) => {
    const staticChildren = doc.children || [];
    if (doc.file === 'operating/plugins.md') return [...staticChildren, ...operatingPluginDocs];
    if (doc.file === 'administering/plugins.md') return [...staticChildren, ...adminPluginDocs];
    return staticChildren;
  };
  const flatten = (list) => list.flatMap((d) => [d, ...flatten(childrenOf(d))]);
  const docs = groups.flatMap((g) => flatten(g.docs));
  const buttons = new Map();
  const openParentOf = new Map();

  async function load(doc, hash) {
    const key = docKey(doc);
    const openParent = openParentOf.get(key);
    if (openParent) openParent(true);
    buttons.forEach((b, k) => b.classList.toggle('active', k === key));
    view.replaceChildren(el('p', { class: 'docs-loading' }, 'Loading…'));
    try {
      const md = doc.plugin ? await api.pluginDoc(doc.plugin, doc.path) : await fetchDoc(doc.file);
      view.innerHTML = renderMarkdown(md);
      postProcessDoc(view, doc, docs, load);
    } catch (e) {
      view.replaceChildren(el('div', { class: 'docs-error' }, failed(`Couldn't load ${doc.name}`, e, () => load(doc, hash))));
    }
    const target = hash && view.querySelector(`[id="${CSS.escape(hash)}"]`);
    if (target) {
      revealTabFor(target);
      target.scrollIntoView();
    } else {
      view.parentElement.scrollTop = 0;
    }
  }
  function showIndex() {
    buttons.forEach((b) => b.classList.remove('active'));
    const grid = el('div', {});
    for (const g of groups) {
      grid.appendChild(el('div', { class: 'docs-index-group' }, g.group));
      grid.appendChild(el('div', { class: 'docs-cards' }, flatten(g.docs).map((doc) => el('button', { type: 'button', class: 'docs-card', onclick: () => load(doc) }, [
        el('span', { class: 'docs-card-name' }, doc.name),
        el('span', { class: 'docs-card-blurb' }, doc.blurb),
      ]))));
    }
    view.replaceChildren(el('h1', {}, 'Documentation'), grid);
  }
  for (const g of groups) {
    nav.appendChild(el('div', { class: 'docs-nav-group' }, g.group));
    for (const doc of g.docs) nav.append(...navEntry(doc, childrenOf(doc), { load, buttons, openParentOf }));
  }
  const initial = initialFile && docs.find((d) => docKey(d) === initialFile);
  if (initial) load(initial); else showIndex();
}

// A doc path with its `.` and `..` segments resolved. Returns null if it
// climbs above the repository root.
function normalizeDocPath(p) {
  const out = [];
  for (const part of p.split('/')) {
    if (part === '..') {
      if (!out.length) return null;
      out.pop();
    } else if (part && part !== '.') out.push(part);
  }
  return out.join('/');
}

const REPO_BLOB = 'https://github.com/palantarr/palantarr/blob/main/';

function activateDocTab(group, index) {
  group.querySelectorAll(':scope > .docs-tabs-bar > .docs-tab').forEach((btn) => {
    const on = btn.dataset.tab === String(index);
    btn.classList.toggle('active', on);
    btn.setAttribute('aria-selected', on ? 'true' : 'false');
  });
  group.querySelectorAll(':scope > .docs-tab-panel').forEach((panel) => {
    panel.hidden = panel.dataset.tab !== String(index);
  });
}

// If an anchor target lives inside a hidden tab panel, switch to its tab first.
function revealTabFor(el) {
  let panel = el && el.closest && el.closest('.docs-tab-panel');
  while (panel) {
    const group = panel.closest('.docs-tabs');
    if (group && panel.dataset.tab != null) activateDocTab(group, panel.dataset.tab);
    panel = group && group.parentElement && group.parentElement.closest('.docs-tab-panel');
  }
}

/** A doc's tab groups: a click or the arrow keys switch tab. */
function wireDocTabs(container) {
  container.querySelectorAll('.docs-tabs').forEach((group) => {
    const tabs = [...group.querySelectorAll(':scope > .docs-tabs-bar > .docs-tab')];
    tabs.forEach((btn, idx) => {
      btn.addEventListener('click', () => activateDocTab(group, btn.dataset.tab));
      btn.addEventListener('keydown', (e) => {
        if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
        e.preventDefault();
        const next = tabs[(idx + (e.key === 'ArrowRight' ? 1 : -1) + tabs.length) % tabs.length];
        activateDocTab(group, next.dataset.tab);
        next.focus();
      });
    });
  });
}

/** A Copy button on each code block. */
function addCopyButtons(container) {
  container.querySelectorAll('pre').forEach((pre) => {
    const code = pre.querySelector('code');
    const text = (code || pre).textContent || '';
    const wrap = el('div', { class: 'docs-code' });
    pre.parentNode.insertBefore(wrap, pre);
    wrap.appendChild(pre);
    let timer = null;
    const btn = el('button', {
      type: 'button',
      class: 'docs-copy',
      title: 'Copy to clipboard',
      onclick: async () => {
        try {
          await copyText(text);
          btn.textContent = 'Copied';
          btn.classList.add('copied');
          clearTimeout(timer);
          timer = setTimeout(() => { btn.textContent = 'Copy'; btn.classList.remove('copied'); }, 1500);
        } catch (e) {
          console.error("Couldn't copy:", e);
          btn.textContent = 'Failed';
          clearTimeout(timer);
          timer = setTimeout(() => { btn.textContent = 'Copy'; }, 1500);
        }
      },
    }, 'Copy');
    wrap.appendChild(btn);
  });
}

/** Where link `a` goes: an in-page anchor scrolls; a web link opens outside;
 *  a `.md` in `docs/`, or a live plugin's guide, switches doc in place
 *  (`load`); any other repository path opens on GitHub. `repoDir` is the
 *  doc's folder in the repository. */
function wireDocLink(a, { container, repoDir, docs, load }) {
  const href = a.getAttribute('href');
  if (!href) return;
  const on = (go) => a.addEventListener('click', (e) => { e.preventDefault(); go(); });
  if (href.startsWith('#')) {
    const id = href.slice(1);
    on(() => {
      const target = id && container.querySelector(`[id="${CSS.escape(id)}"]`);
      if (target) {
        revealTabFor(target);
        target.scrollIntoView();
      }
    });
    return;
  }
  if (webLink(href)) { on(() => openExternal(href)); return; }
  if (/^mailto:/i.test(href)) return;
  const [filePart, hash = ''] = href.split('#');
  const repoPath = normalizeDocPath(repoDir + filePart);
  if (repoPath && /\.md$/i.test(repoPath)) {
    if (repoPath.startsWith('docs/')) {
      const coreFile = repoPath.slice(5);
      const base = coreFile.split('/').pop();
      const known = docs.find((d) => !d.plugin && d.file === coreFile)
        || docs.find((d) => !d.plugin && d.file.split('/').pop() === base);
      on(() => load(known || { name: base, file: coreFile }, hash));
      return;
    }
    const pm = repoPath.match(/^plugins\/([^/]+)\/docs\/(.+\.md)$/i);
    const liveDoc = pm && docs.find((d) => d.plugin === pm[1] && d.path === pm[2]);
    if (liveDoc) { on(() => load(liveDoc, hash)); return; }
  }
  // Non-doc repo path or an uninstalled plugin's guide: open on GitHub.
  if (repoPath) {
    const url = REPO_BLOB + repoPath + (hash ? '#' + hash : '');
    on(() => openExternal(url));
    return;
  }
  // Climbing out of the repository: nowhere to go.
  a.removeAttribute('href');
}

// Relative images resolve under the doc's own folder (or the plugin's
// /v1/docs/); links go as wireDocLink says.
function postProcessDoc(container, doc, docs, load) {
  const relPath = doc.plugin ? doc.path : doc.file;
  const dir = relPath.includes('/') ? relPath.slice(0, relPath.lastIndexOf('/') + 1) : '';
  const repoDir = doc.plugin ? `plugins/${doc.plugin}/docs/${dir}` : `docs/${dir}`;
  wireDocTabs(container);
  addCopyButtons(container);
  container.querySelectorAll('img[src]').forEach((img) => {
    const src = img.getAttribute('src');
    if (!src || /^(https?:|\/|data:)/.test(src)) return;
    // One climbing out of a plugin's docs isn't loaded from the app instead.
    const inDocs = doc.plugin ? normalizeDocPath(dir + src) : true;
    if (inDocs) img.setAttribute('src', doc.plugin ? pluginDocUrl(doc.plugin, inDocs) : 'assets/docs/' + dir + src);
    else img.removeAttribute('src');
  });
  container.querySelectorAll('a[href]').forEach((a) => wireDocLink(a, { container, repoDir, docs, load }));
}
