// Editable Home dashboard backed by GridStack.js (vendored in web/vendor/gridstack/).
//
// Every widget is either a core shell tile (`shell:health`, `shell:plugins`) or a
// live plugin's `home.widget` fill (`stat`, `stats`, `list`, `component`).
// Layouts are stored per user in their settings (`settings.home`), starting from
// the admin-configured instance default (`GET /api/v1/home/default`) or an automatic
// default grid. Their time range and refresh are kept apart (`settings.home_context`),
// so choosing one doesn't make the default layout theirs.

import { api, isDemo } from './api.js';
import { el, clear, readOr, toast } from './dom.js';
import { failed } from './el.js';
import { saving, notSaved } from './failures.js';
import { every } from './every.js';
import { placeable } from './widget-params.js';
import { DEFAULT_HTML, renderWidgetContent } from './home-widgets.js';
import { openConfigureModal } from './home-config.js';
import { openModal } from './modal.js';

const TIME_RANGES = [
  ['', 'Default window'],
  ['7d', 'Next 7 days'],
  ['14d', 'Next 14 days'],
  ['30d', 'Next 30 days'],
  ['90d', 'Next 90 days'],
];

const REFRESH_OPTIONS = [
  [0, 'Auto-refresh: Off'],
  [30, 'Every 30s'],
  [60, 'Every 1m'],
  [300, 'Every 5m'],
];

const SHELL_WIDGETS = [
  {
    plugin: 'shell',
    id: 'health',
    label: 'Health',
    description: 'System health status from the Doctor',
    content: { kind: 'stat' },
    size: { w: 3, h: 2, min_w: 2, min_h: 2 },
    parameters: [],
    uses_time_range: false,
  },
  {
    plugin: 'shell',
    id: 'plugins',
    label: 'Plugins',
    description: 'Count of live registered plugins',
    content: { kind: 'stat' },
    size: { w: 3, h: 2, min_w: 2, min_h: 2 },
    parameters: [],
    uses_time_range: false,
  },
  {
    plugin: 'shell',
    id: 'buttons',
    label: 'Button panel',
    description: 'Configurable grid of custom links and quick-action buttons',
    content: { kind: 'custom' },
    size: { w: 6, h: 2, min_w: 2, min_h: 2 },
    parameters: [
      {
        id: 'columns',
        label: 'Columns',
        kind: 'select',
        default: 'auto',
        options: [
          { value: 'auto', label: 'Auto' },
          { value: '1', label: '1 column' },
          { value: '2', label: '2 columns' },
          { value: '3', label: '3 columns' },
          { value: '4', label: '4 columns' },
        ],
      },
      {
        id: 'style',
        label: 'Button style',
        kind: 'select',
        default: 'filled',
        options: [
          { value: 'filled', label: 'Filled tiles' },
          { value: 'outline', label: 'Outlined' },
          { value: 'compact', label: 'Compact pills' },
        ],
      },
      {
        id: 'buttons',
        label: 'Buttons',
        kind: 'buttons',
        description: 'Internal #routes (like #plugins, or #view?plugin=…&id=… for a screen) or external https:// URLs. None set: the first screens in your sidebar.',
      },
    ],
    uses_time_range: false,
  },
  {
    plugin: 'shell',
    id: 'html',
    label: 'Custom HTML',
    description: 'Custom formatted HTML note, banner, or links (scripts stripped)',
    content: { kind: 'custom' },
    size: { w: 6, h: 3, min_w: 2, min_h: 2 },
    parameters: [
      {
        id: 'html',
        label: 'HTML content',
        kind: 'html',
        default: DEFAULT_HTML,
        description: 'Supports headings, paragraphs, lists, tables, badges, and links. Scripts and unsafe attributes are stripped.',
      },
    ],
    uses_time_range: false,
  },
];

let stopRefresh = null;
let activeGrid = null;
/** A grid row's height, in pixels. */
const ROW_PX = 58;
/** The rows of each widget grown to its content (fitToContent), as laid out. */
let laidOutRows = new Map();
/** The grid's columns when last fitted. */
let columns = 0;

/** The grid let go, its elements left to the page. */
function dropGrid() {
  try { activeGrid.destroy(false); } catch (e) { console.warn("Couldn't let the grid go:", e); }
  activeGrid = null;
}

/** Tears down any active GridStack instance and auto-refresh timer on route exit. */
export function teardownHome() {
  if (stopRefresh) {
    stopRefresh();
    stopRefresh = null;
  }
  if (activeGrid) {
    dropGrid();
  }
}

function defaultSizeFor(fill) {
  if (fill && fill.size && fill.size.w && fill.size.h) {
    return {
      w: Math.min(12, Math.max(1, Number(fill.size.w) || 4)),
      h: Math.max(1, Number(fill.size.h) || 2),
      minW: fill.size.min_w ? Math.min(12, Math.max(1, Number(fill.size.min_w))) : 2,
      minH: fill.size.min_h ? Math.max(1, Number(fill.size.min_h)) : 2,
      maxW: fill.size.max_w ? Math.min(12, Math.max(1, Number(fill.size.max_w))) : undefined,
      maxH: fill.size.max_h ? Math.max(1, Number(fill.size.max_h)) : undefined,
    };
  }
  const kind = fill && fill.content && fill.content.kind;
  if (kind === 'stat') return { w: 3, h: 2, minW: 2, minH: 2 };
  if (kind === 'stats') return { w: 6, h: 2, minW: 3, minH: 2 };
  if (kind === 'component') return { w: 6, h: 4, minW: 3, minH: 3 };
  return { w: 6, h: 4, minW: 3, minH: 2 };
}

function defaultParamsFor(fill) {
  const out = {};
  for (const p of (fill && fill.parameters) || []) {
    if (p.default != null && p.default !== '') {
      out[p.id] = Array.isArray(p.default) ? JSON.parse(JSON.stringify(p.default)) : p.default;
    }
  }
  return out;
}

function nextId(widgets) {
  let n = (widgets || []).length + 1;
  const used = new Set((widgets || []).map((w) => w.id));
  while (used.has(`w-${n}`)) n += 1;
  return `w-${n}`;
}

/** `widgets` side by side in their order, each as wide as it is, a new row
 *  begun where the next doesn't fit, and at the `breakAt`th. */
function inRows(widgets, breakAt = 0) {
  let x = 0;
  let y = 0;
  let rowH = 0;
  return widgets.map((w, i) => {
    if (x + w.w > 12 || i === breakAt) {
      y += rowH;
      x = 0;
      rowH = 0;
    }
    const placed = { ...w, x, y };
    x += w.w;
    rowH = Math.max(rowH, w.h);
    return placed;
  });
}

/** Builds an automatic default 12-column grid from live `home.widget` fills. */
export function autoDefaultLayout(fills) {
  const list = [
    ...SHELL_WIDGETS.filter((f) => f.id !== 'buttons' && f.id !== 'html'),
    ...(fills || []).filter(placeable),
  ];
  const isTile = (f) => f.content && (f.content.kind === 'stat' || f.content.kind === 'stats');
  const tiles = list.filter(isTile);
  const widgets = [];
  for (const f of [...tiles, ...list.filter((f) => !isTile(f))]) {
    const { w, h } = defaultSizeFor(f);
    widgets.push({ id: nextId(widgets), plugin: f.plugin, widget: f.id, w, h, parameters: defaultParamsFor(f) });
  }
  return { version: 1, context: { time_range: '', refresh_secs: 0 }, widgets: inRows(widgets, tiles.length) };
}

function normalizeLayout(raw, fills) {
  if (!raw || typeof raw !== 'object' || !Array.isArray(raw.widgets)) {
    return autoDefaultLayout(fills);
  }
  const widgets = raw.widgets
    .filter((w) => w && typeof w.plugin === 'string' && typeof w.widget === 'string')
    .map((w, idx) => ({
      id: typeof w.id === 'string' && w.id ? w.id : `w-${idx + 1}`,
      plugin: w.plugin,
      widget: w.widget,
      title: typeof w.title === 'string' && w.title.trim() ? w.title.trim() : undefined,
      x: Number.isFinite(Number(w.x)) ? Math.max(0, Math.min(11, Math.round(Number(w.x)))) : 0,
      y: Number.isFinite(Number(w.y)) ? Math.max(0, Math.round(Number(w.y))) : 0,
      w: Number.isFinite(Number(w.w)) ? Math.max(1, Math.min(12, Math.round(Number(w.w)))) : 4,
      h: Number.isFinite(Number(w.h)) ? Math.max(1, Math.round(Number(w.h))) : 2,
      parameters: w.parameters && typeof w.parameters === 'object' ? { ...w.parameters } : {},
    }));
  return { version: 1, context: normalizeContext(raw.context), widgets };
}

/** A layout's time range and refresh interval, each as it should be. */
function normalizeContext(raw) {
  const ctx = raw && typeof raw === 'object' ? raw : {};
  return {
    time_range: typeof ctx.time_range === 'string' ? ctx.time_range : '',
    refresh_secs: Number.isFinite(Number(ctx.refresh_secs)) ? Math.max(0, Number(ctx.refresh_secs)) : 0,
  };
}

/** The Home a user sees: their `own` layout, else `fallback` (the instance
 *  default, else the automatic one from `fills`), with their own time range
 *  and refresh (`context`) over the layout's. */
export function homeLayout({ own, fallback, context }, fills) {
  const layout = normalizeLayout(own || fallback, fills);
  if (context && typeof context === 'object') layout.context = normalizeContext({ ...layout.context, ...context });
  return layout;
}

function cloneLayout(layout) {
  return JSON.parse(JSON.stringify(layout));
}

/** What the user keeps of Home: their `own` layout and their `context`
 *  (time range and refresh), each null when they have none. */
async function loadUserHome(mySettings) {
  const object = (v) => (v && typeof v === 'object' ? v : null);
  const s = await readOr('your home', mySettings(), {});
  return { own: object(s && s.home), context: object(s && s.home_context) };
}

/** `value` kept as the user's setting `key`, or removed when null. */
async function saveUserHome(key, value, updateMySettings) {
  await updateMySettings((s) => {
    if (value) s[key] = value;
    else delete s[key];
  });
}

const saveUserHomeLayout = (layout, updateMySettings) => saveUserHome('home', layout, updateMySettings);

/** Appends a widget instance to the user's Home layout (used by `host.pinToHome`). */
export async function pinWidgetToHome({ spec, fills, mySettings, updateMySettings }) {
  let base = (await loadUserHome(mySettings)).own;
  if (!base) {
    const def = await readOr('the default home', api.homeDefault(), null);
    base = def || autoDefaultLayout(fills);
  }
  const layout = normalizeLayout(base, fills);
  const fill = (fills || []).find((f) => f.plugin === spec.plugin && f.id === spec.widget);
  const sz = defaultSizeFor(fill);
  const maxY = layout.widgets.reduce((m, w) => Math.max(m, (w.y || 0) + (w.h || 2)), 0);
  const item = {
    id: nextId(layout.widgets),
    plugin: spec.plugin,
    widget: spec.widget,
    ...(spec.title ? { title: spec.title } : {}),
    x: 0,
    y: maxY,
    w: Math.min(12, Math.max(1, spec.w || sz.w)),
    h: Math.max(1, spec.h || sz.h),
    parameters: { ...defaultParamsFor(fill), ...(spec.parameters || {}) },
  };
  layout.widgets.push(item);
  await saveUserHomeLayout(layout, updateMySettings);
  toast(`Pinned "${spec.title || (fill && fill.label) || spec.widget}" to Home`);
  return item;
}

// ── The grid ─────────────────────────────────────────────────────────
// One Home on screen at a time: `home` is its state (the layouts saved and
// being edited, whether it's being edited, the Doctor's report, its
// elements, and what it was given by the app).

/** The layout `widgets` after it was arranged in one column, as on a phone
 *  (`rows`: each one's id, `y` and `h` there). A column says nothing of
 *  where they are side by side, so that's kept: only their heights are taken,
 *  and their order, if it was changed. */
export function fromOneColumn(widgets, rows) {
  const row = new Map(rows.map((r) => [r.id, r]));
  const sized = widgets.map((w) => ({ ...w, h: row.get(w.id)?.h ?? w.h }));
  const before = [...sized].sort((a, b) => a.y - b.y || a.x - b.x);
  const after = [...sized].sort((a, b) => (row.get(a.id)?.y ?? 1e6) - (row.get(b.id)?.y ?? 1e6));
  return after.every((w, i) => w.id === before[i].id) ? sized : inRows(after);
}

/** The grid's positions into the layout being edited. */
function syncPositionsFromGrid(home) {
  if (!activeGrid) return;
  if (activeGrid.getColumn() === 1) {
    const rows = (activeGrid.engine.nodes || []).map((node) => {
      const id = node.id || (node.el && node.el.dataset.widgetId);
      return { id, y: node.y, h: laidOutRows.get(id) ?? node.h };
    });
    // Each widget stays the object it was: a settings dialog may hold it.
    const placed = fromOneColumn(home.draft.widgets, rows);
    const byId = new Map(home.draft.widgets.map((w) => [w.id, w]));
    home.draft.widgets = placed.map((w) => Object.assign(byId.get(w.id), w));
    return;
  }
  const byId = new Map(home.draft.widgets.map((w) => [w.id, w]));
  for (const node of activeGrid.engine.nodes || []) {
    const id = node.id || (node.el && node.el.dataset.widgetId);
    const target = byId.get(id);
    if (target) {
      target.x = node.x;
      target.y = node.y;
      target.w = node.w;
      target.h = laidOutRows.get(id) ?? node.h;
    }
  }
}

/** While viewed, a tile takes the rows its content needs where it's laid
 *  out with fewer: a count of tiles, or a phone's one column, would have it
 *  cut off. Editing, it's as it was laid out, which is all that's kept. */
function fitToContent(home) {
  if (!activeGrid) return;
  activeGrid.batchUpdate();
  // Back from one column, the grid would order what has grown its own way.
  if (!home.editing && columns === 1 && activeGrid.getColumn() !== 1) {
    const placed = [...home.draft.widgets].sort((a, b) => a.y - b.y || a.x - b.x);
    for (const { id, x, y, w, h } of placed) activeGrid.update(gridItem(home, id), { x, y, w, h });
  }
  columns = activeGrid.getColumn();
  for (const node of [...activeGrid.engine.nodes]) {
    const id = node.el.dataset.widgetId;
    const laidOut = laidOutRows.get(id) ?? node.h;
    const rows = home.editing ? laidOut : Math.max(laidOut, rowsNeeded(node.el));
    if (rows === laidOut) laidOutRows.delete(id);
    else laidOutRows.set(id, laidOut);
    if (rows !== node.h) activeGrid.update(node.el, { h: rows });
  }
  activeGrid.batchUpdate(false);
}

/** Widget `id`'s place in the grid. */
const gridItem = (home, id) => home.gridHost.querySelector(`[data-widget-id="${CSS.escape(id)}"]`);

/** The rows the tiles of widget `item` need; 0 for one without any. */
function rowsNeeded(item) {
  const stats = item.querySelector('.home-stats-grid');
  if (!stats || !stats.children.length) return 0;
  const tiles = [...stats.children].map((tile) => tile.getBoundingClientRect());
  const height = Math.max(...tiles.map((r) => r.bottom)) - Math.min(...tiles.map((r) => r.top));
  // What's around the tiles is the same however far the grid's animation
  // of it growing has got.
  const around = item.offsetHeight - stats.parentElement.clientHeight;
  return Math.ceil((height + around) / ROW_PX);
}

/** Widget `w`'s content into `container`. */
/** Widget `w`'s content in `container`: one that can't be drawn says why,
 *  with Retry, and the rest still are. */
function drawWidget(home, w, container) {
  try {
    fillWidget(home, w, container);
  } catch (e) {
    container.replaceChildren(failed("Couldn't draw this widget", e, () => drawWidget(home, w, container)));
  }
}

function fillWidget(home, w, container) {
  const { cache, pluginName, dayLabel, typeIcon, hostFor, scope } = home.app;
  const timeRange = (home.draft.context && home.draft.context.time_range) || '';
  renderWidgetContent(w, home.findDef(w.plugin, w.widget), container, {
    cache, pluginName, dayLabel, typeIcon, hostFor, scope, doctor: home.doctor, timeRange, drawn: () => fitToContent(home),
  });
}

/** Widget `w`'s settings, as edited, onto the grid. */
function configure(home, w, def) {
  syncPositionsFromGrid(home);
  openConfigureModal(w, def, { views: home.app.cache.contributions.views, onApply: () => mountGrid(home) });
}

/** Widget `w`'s card in the grid: its chrome for editing (drag, configure,
 *  remove) and its content. */
function makeGridItemEl(home, w) {
  const def = home.findDef(w.plugin, w.widget);
  const sz = defaultSizeFor(def);
  const title = w.title || (def && def.label) || `${w.plugin}: ${w.widget}`;
  const bodyEl = el('div', { class: 'home-widget-body' });
  const editBar = el('div', { class: 'home-widget-chrome' }, [
    el('span', { class: 'home-drag-handle', title: 'Drag to move' }, '⋮⋮'),
    el('span', { class: 'home-chrome-title' }, title),
    def ? el('button', {
      class: 'icon-btn home-chrome-btn',
      type: 'button',
      title: 'Configure widget',
      'aria-label': `Configure ${title}`,
      onclick: (e) => { e.stopPropagation(); configure(home, w, def); },
    }, '⚙') : null,
    el('button', {
      class: 'icon-btn home-chrome-btn danger',
      type: 'button',
      title: 'Remove widget',
      'aria-label': `Remove ${title}`,
      onclick: (e) => {
        e.stopPropagation();
        syncPositionsFromGrid(home);
        home.draft.widgets = home.draft.widgets.filter((x) => x.id !== w.id);
        mountGrid(home);
      },
    }, '✕'),
  ]);
  const card = el('div', { class: 'grid-stack-item-content card home-widget-card' + (!def ? ' unavailable' : ''), 'data-region': 'tile' }, [
    editBar,
    bodyEl,
  ]);
  const item = el('div', {
    class: 'grid-stack-item',
    'gs-id': w.id,
    'gs-x': String(w.x),
    'gs-y': String(w.y),
    'gs-w': String(w.w),
    'gs-h': String(w.h),
    'gs-min-w': String(sz.minW),
    'gs-min-h': String(sz.minH),
    ...(sz.maxW ? { 'gs-max-w': String(sz.maxW) } : {}),
    ...(sz.maxH ? { 'gs-max-h': String(sz.maxH) } : {}),
    'data-widget-id': w.id,
  }, card);
  drawWidget(home, w, bodyEl);
  return item;
}

/** The layout being edited, drawn as the grid (movable while editing). */
function mountGrid(home) {
  if (activeGrid) {
    dropGrid();
  }
  laidOutRows = new Map();
  columns = 0;
  clear(home.gridHost);
  home.wrap.classList.toggle('home-editing', home.editing);
  if (!home.draft.widgets.length) {
    home.gridHost.appendChild(el('div', { class: 'empty-state full-row' }, [
      el('h3', {}, 'No widgets on Home'),
      el('div', {}, home.editing ? 'Click "+ Add widget" to place widgets from your plugins.' : 'Click "Edit" to add widgets from your plugins.'),
    ]));
    return;
  }
  for (const w of home.draft.widgets) home.gridHost.appendChild(makeGridItemEl(home, w));
  if (typeof window.GridStack !== 'undefined') {
    activeGrid = window.GridStack.init({
      column: 12,
      cellHeight: ROW_PX,
      margin: 6,
      float: false,
      staticGrid: !home.editing,
      animate: true,
      handle: '.home-drag-handle, .home-widget-chrome',
      columnOpts: {
        breakpointForWindow: true,
        breakpoints: [{ w: 768, c: 1 }],
      },
    }, home.gridHost);
    activeGrid.on('change', () => { if (home.editing) syncPositionsFromGrid(home); fitToContent(home); });
    // A tile's width says how many fit beside each other, so how many rows.
    const resized = new ResizeObserver(() => fitToContent(home));
    for (const node of activeGrid.engine.nodes) resized.observe(node.el);
  }
}

/** The widgets `which` picks drawn again (each answers on its own). */
function redrawWidgets(home, which = () => true) {
  if (!home.gridHost.isConnected) return;
  for (const w of home.draft.widgets.filter(which)) {
    const node = gridItem(home, w.id)?.querySelector('.home-widget-body');
    if (node) drawWidget(home, w, node);
  }
}

/** The Doctor's report read again, and the widgets showing it drawn with it
 *  when it answers: the rest never wait for it. */
function readDoctor(home) {
  readOr('the Doctor', api.doctor(), null).then((doctor) => {
    if (!doctor) return;
    home.doctor = doctor;
    redrawWidgets(home, (w) => w.plugin === 'shell' && w.widget === 'health');
  });
}

/** Every widget drawn again, and the Doctor's report read again. */
function refreshAllWidgets(home) {
  redrawWidgets(home);
  readDoctor(home);
}

/** Refreshes every widget on the layout's interval, while not editing. */
function configureAutoRefresh(home) {
  if (stopRefresh) {
    stopRefresh();
    stopRefresh = null;
  }
  const secs = Number((home.draft.context && home.draft.context.refresh_secs) || 0);
  if (secs > 0) {
    stopRefresh = every(secs * 1000, () => {
      if (!home.gridHost.isConnected) { teardownHome(); return; }
      if (!home.editing) refreshAllWidgets(home);
    });
  }
}

/** Saves the time range and refresh interval chosen, alone: the layout
 *  stays the default's until they save one of their own. */
async function persistContextChange(home) {
  home.saved.context = { ...home.draft.context };
  await saving(toast)(() => saveUserHome('home_context', home.saved.context, home.app.updateMySettings));
}

/** Switches editing on or off, the layout back to the one saved. */
function setEditing(home, editing) {
  home.editing = editing;
  home.draft = cloneLayout(home.saved);
  renderToolbar(home);
  mountGrid(home);
}

/** The toolbar while viewing: the time range, the refresh interval, refresh
 *  now, and Edit. */
function viewToolbar(home) {
  const ctx = home.draft.context;
  const rangeSel = el('select', {
    class: 'view-select',
    'aria-label': 'Dashboard time range',
    title: 'Shared time range for time-aware widgets',
    onchange: async () => {
      ctx.time_range = rangeSel.value;
      await persistContextChange(home);
      refreshAllWidgets(home);
    },
  }, TIME_RANGES.map(([val, lbl]) => el('option', { value: val, selected: (ctx.time_range || '') === val }, lbl)));
  const refreshSel = el('select', {
    class: 'view-select',
    'aria-label': 'Auto-refresh interval',
    title: 'Auto-refresh widgets',
    onchange: async () => {
      ctx.refresh_secs = Number(refreshSel.value) || 0;
      configureAutoRefresh(home);
      await persistContextChange(home);
    },
  }, REFRESH_OPTIONS.map(([secs, lbl]) => el('option', { value: String(secs), selected: Number(ctx.refresh_secs || 0) === secs }, lbl)));
  return [
    rangeSel,
    refreshSel,
    el('button', { class: 'btn btn-xs', type: 'button', title: 'Refresh widgets now', onclick: () => refreshAllWidgets(home) }, '↻'),
    el('button', { class: 'btn btn-xs', type: 'button', onclick: () => setEditing(home, true) }, 'Edit'),
  ];
}

/** The toolbar while editing: add a widget, reset to the default, set it as
 *  the default (admins), cancel, save. */
function editToolbar(home) {
  return [
    el('button', { class: 'btn btn-xs btn-primary', type: 'button', onclick: () => openAddWidgetModal(home) }, '+ Add widget'),
    el('button', {
      class: 'btn btn-xs',
      type: 'button',
      onclick: async () => {
        syncPositionsFromGrid(home);
        const def = await readOr('the default home', api.homeDefault(), null);
        home.draft = { ...normalizeLayout(def, home.fills), context: home.draft.context };
        mountGrid(home);
        toast('Loaded default layout (click Save to keep)');
      },
    }, 'Reset to default'),
    home.isAdmin ? el('button', {
      class: 'btn btn-xs',
      type: 'button',
      title: 'Save this layout as the default Home for new users and resets',
      onclick: async () => {
        syncPositionsFromGrid(home);
        try {
          await api.saveHomeDefault(home.draft);
          toast('Saved as instance default Home');
        } catch (e) { toast(notSaved(e), true); }
      },
    }, 'Set as default') : null,
    el('button', { class: 'btn btn-xs', type: 'button', onclick: () => setEditing(home, false) }, 'Cancel'),
    el('button', {
      class: 'btn btn-xs btn-primary',
      type: 'button',
      onclick: async () => {
        syncPositionsFromGrid(home);
        try {
          await saveUserHomeLayout(home.draft, home.app.updateMySettings);
          home.saved = cloneLayout(home.draft);
          setEditing(home, false);
          toast('Home layout saved');
        } catch (e) { toast(notSaved(e), true); }
      },
    }, 'Save'),
  ];
}

function renderToolbar(home) {
  home.actionsBar.replaceChildren(...(home.editing ? editToolbar(home) : viewToolbar(home)).filter(Boolean));
}

/** Widget `def` added at the bottom of the layout being edited; one with
 *  settings has them opened. */
function addWidget(home, def) {
  const sz = defaultSizeFor(def);
  const maxY = home.draft.widgets.reduce((m, w) => Math.max(m, (w.y || 0) + (w.h || 2)), 0);
  const added = {
    id: nextId(home.draft.widgets),
    plugin: def.plugin,
    widget: def.id,
    x: 0,
    y: maxY,
    w: sz.w,
    h: sz.h,
    parameters: defaultParamsFor(def),
  };
  home.draft.widgets.push(added);
  mountGrid(home);
  if ((def.parameters || []).length) configure(home, added, def);
}

/** Every widget there is to add, by plugin. */
function openAddWidgetModal(home) {
  syncPositionsFromGrid(home);
  const groups = new Map();
  for (const def of home.catalogue) {
    const g = def.plugin === 'shell' ? 'Core' : home.app.pluginName(def.plugin);
    if (!groups.has(g)) groups.set(g, []);
    groups.get(g).push(def);
  }
  let close = () => {};
  const list = el('div', { class: 'home-picker-list' });
  for (const [groupName, defs] of groups.entries()) {
    list.appendChild(el('div', { class: 'group-head p-0 mt-12' }, groupName));
    for (const def of defs) {
      const sz = defaultSizeFor(def);
      const kindLabel = (def.content && def.content.kind) || 'widget';
      const n = (def.parameters || []).length;
      list.appendChild(el('div', { class: 'row home-picker-row' }, [
        el('div', { class: 'flex-1 min-w-0' }, [
          el('div', { class: 'row-title' }, def.label),
          el('div', { class: 'muted text-xs' },
            `${kindLabel} · ${sz.w}×${sz.h}${def.uses_time_range ? ' · uses time range' : ''}${n ? ` · ${n} setting${n === 1 ? '' : 's'}` : ''}`),
        ]),
        el('button', { class: 'btn btn-xs btn-primary', type: 'button', onclick: () => { close(); addWidget(home, def); } }, 'Add'),
      ]));
    }
  }
  close = openModal('home-add', el('div', { class: 'settings-modal w-540' }, [
    el('div', { class: 'settings-head' }, [
      el('h3', {}, 'Add widget'),
      el('button', { class: 'icon-btn', type: 'button', title: 'Close', 'aria-label': 'Close', onclick: () => close() }, '✕'),
    ]),
    el('div', { class: 'settings-body' }, list),
  ]));
}

/** Renders the editable Home dashboard view. `app`: what the app lends it
 *  (`cache`, `can`, `scope`, `hostFor`, `pluginName`, `dayLabel`, `typeIcon`,
 *  `pageHead`, `mySettings`, `updateMySettings`, `setAfterRender`). */
export async function renderHomeGrid(app) {
  teardownHome();
  const fills = app.scope.fills('home.widget');
  const catalogue = [...SHELL_WIDGETS, ...fills];
  // The layout, not the Doctor: its widgets fill in when it answers.
  const [{ own, context }, adminDefault] = await Promise.all([
    loadUserHome(app.mySettings),
    readOr('the default home', api.homeDefault(), null),
  ]);
  const saved = homeLayout({ own, fallback: adminDefault, context }, fills);
  const home = {
    app,
    fills,
    catalogue,
    findDef: (plugin, widget) => catalogue.find((f) => f.plugin === plugin && f.id === widget),
    doctor: null,
    saved,
    draft: cloneLayout(saved),
    editing: false,
    isAdmin: !isDemo() && app.can('manage_plugins'),
    wrap: el('div', { class: 'home-view' }),
    actionsBar: el('div', { class: 'home-toolbar' }),
    gridHost: el('div', { class: 'grid-stack home-grid' }),
  };
  const appName = (app.cache.branding && app.cache.branding.app_name) || 'palantarr';
  home.wrap.append(app.pageHead('Home', `${appName} at a glance`, home.actionsBar), el('div', { class: 'page-body' }, home.gridHost));
  renderToolbar(home);
  app.setAfterRender(() => {
    mountGrid(home);
    configureAutoRefresh(home);
    readDoctor(home);
  });
  return home.wrap;
}
