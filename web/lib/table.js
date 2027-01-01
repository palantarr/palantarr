// Reusable data table: click-to-sort column headers + a per-column filter row,
// with a live "showing X of Y" count and a clear-filters affordance. Framework-
// free, built on the same `el`/`clear` helpers as the rest of the frontend.
//
// A column is:
//   {
//     label,                    // header text
//     value: (row) => primitive // sort key + filter text (string | number)
//     render: (row) => node|str // cell content; defaults to text of value()
//     sort: 'text'|'number'|false // sortable + how to compare (default 'text')
//     filter: boolean           // show a filter input for this column (default true)
//     align: 'right'            // cell + header text-align
//     class: 'wrap'             // extra class on the <td>
//   }
//
// Options: { initialSort:{index,dir}, emptyText, predicate:(row)=>bool,
//            onRowClick:(row)=>void,
//            toolbar:[nodes] }. `predicate` is an external filter the caller can
// flip (e.g. "flagged only") and then call the returned node's `.refresh()`.
//
// A table's state is one object, `t`, that the functions below share:
// { columns, rows, opts, filters, choiceSel, choiceSync, sortIndex, sortDir,
//   page, pageSize, persist, selectable, keyOf, selected, lastShown, ui, render }.

import { el, clear, toast } from './dom.js';

// Default per-column filter matcher. Comma-separated terms are OR'd; a term
// prefixed with `!` excludes. Both `value` and `query` are already lower-cased.
//   "active, resolved"  → state is active OR resolved
//   "!closed"           → anything except closed
//   "active, !wip"      → active AND not wip
export function matchesFilter(value, query) {
  const pos = [];
  const neg = [];
  for (const raw of query.split(',')) {
    const t = raw.trim();
    if (!t) continue;
    if (t[0] === '!') { const n = t.slice(1).trim(); if (n) neg.push(n); }
    else pos.push(t);
  }
  if (neg.some((n) => value.includes(n))) return false;
  return pos.length === 0 || pos.some((p) => value.includes(p));
}

// Funnel glyph for choice-filter columns (theme-aware via currentColor).
const FUNNEL_SVG =
  '<svg viewBox="0 0 16 16" width="11" height="11" aria-hidden="true">' +
  '<path fill="currentColor" d="M1.4 2h13.2a.5.5 0 0 1 .38.82L10 9.2v4a.5.5 0 0 1-.72.45l-2-1A.5.5 0 0 1 7 12.2V9.2L1.02 2.82A.5.5 0 0 1 1.4 2Z"/></svg>';

// Clicks on these inside a row are theirs, not the row's.
const CONTROLS = 'a, button, input, select, label';

export function dataTable(columns, rows, opts = {}) {
  const t = {
    columns, rows, opts,
    filters: columns.map(() => ''),
    // Per-column checkbox filter (opt-in via col.filterChoices). null = no filter
    // (all values pass); a Set of lower-cased allowed values = show only those.
    choiceSel: columns.map(() => null),
    choiceSync: [], // fns that refresh each funnel button's active state
    sortIndex: opts.initialSort?.index ?? null,
    sortDir: opts.initialSort?.dir ?? 1, // 1 asc, -1 desc
    page: 0,
    pageSize: opts.pageSize > 0 ? opts.pageSize : 0, // 0 = show all
    // Optional cross-refresh persistence: a user's storage slot
    // (lib/user-storage.js) the filters, choices and sort are mirrored to.
    persist: opts.persist || null,
    // Multi-select. `selected` holds row keys; selection persists across filtering
    // + sorting (by key), so hidden-but-selected rows stay selected.
    selectable: !!opts.selectable,
    keyOf: opts.rowKey || ((row) => row.id ?? JSON.stringify(row)),
    selected: new Set(),
    lastShown: rows, // the filtered+sorted set, for select-all + header state
    render: () => {},
  };
  // Rehydrated BEFORE the header inputs are built, so their initial values
  // reflect the restored state.
  loadState(t);
  const head = headRows(t);
  const tbody = el('tbody');
  const table = el('table', {}, [el('thead', {}, [head.headRow, head.filterRow]), tbody]);
  const tableWrap = el('div', { class: 'table-wrap' }, table);
  const bar = chrome(t);
  // `noToolbar` omits the built-in toolbar row (the caller supplies a lifted toolbar,
  // e.g. shared across a table+board view); the per-column filter row + selection API
  // still work, so the external toolbar can drive them.
  const wrap = el('div', {}, opts.noToolbar ? [tableWrap, bar.pager] : [bar.toolbar, tableWrap, bar.pager]);
  if (opts.fill) fill(wrap, table, head.headRow);
  t.ui = { ...head, ...bar, tbody };
  t.render = () => render(t);
  exposeApi(wrap, t);
  t.render();
  return wrap;
}

// Fill mode: the wrap becomes a flex column so only the table scrolls (header +
// toolbar stay fixed). Keep the sticky filter row's offset in sync with the real
// header-row height, which varies with zoom / font.
function fill(wrap, table, headRow) {
  wrap.classList.add('dt-fill');
  if (typeof ResizeObserver === 'function') {
    const ro = new ResizeObserver(() => {
      table.style.setProperty('--dt-head-h', `${headRow.offsetHeight}px`);
    });
    ro.observe(headRow);
  }
}

/** What the returned node offers its caller. */
function exposeApi(wrap, t) {
  const { rows, selected, keyOf } = t;
  wrap.refresh = t.render;
  // Swap the underlying data in place and re-render, KEEPING filters, sort, page,
  // and selection (selection is by key, so still-present rows stay selected). Lets a
  // caller refresh row data after a mutation without rebuilding the whole view (and
  // losing the user's filter). Mutates the array in place so all closures see it.
  wrap.setRows = (next) => {
    rows.length = 0;
    rows.push(...(next || []));
    t.render();
  };
  // Expose the current selection for callers that act on it (bulk operations).
  wrap.getSelection = () => rows.filter((r) => selected.has(keyOf(r)));
  // The current filtered+sorted set (ALL matching rows, not just the visible page) -
  // for exporting exactly what the user has narrowed to.
  wrap.getVisibleRows = () => t.lastShown.slice();
  wrap.clearSelection = () => { selected.clear(); t.render(); };
  // Selection API for an external (lifted) view - e.g. a board that drives the SAME
  // selection so the shared action buttons act on it, whichever view is showing.
  wrap.isSelected = (key) => selected.has(key);
  wrap.setSelected = (key, on) => { if (on) selected.add(key); else selected.delete(key); t.render(); };
  wrap.selectKeys = (keys, on) => {
    for (const k of keys) { if (on) selected.add(k); else selected.delete(k); }
    t.render();
  };
  wrap.resetFilters = () => resetFilters(t);
}

// ── Header: the sort row and the filter row ──

function headRows(t) {
  const headRow = el('tr', { class: 'dt-head' });
  const filterRow = el('tr', { class: 'dt-filter' });
  const arrows = [];
  const headCells = [];
  let headCheckbox = null;
  if (t.selectable) {
    headCheckbox = el('input', { type: 'checkbox', class: 'dt-check', title: 'Select all', onchange: () => toggleAll(t) });
    headRow.appendChild(el('th', { class: 'dt-check-cell' }, headCheckbox));
    filterRow.appendChild(el('th', { class: 'dt-check-cell' }));
  }
  t.columns.forEach((col, i) => {
    const sortable = col.sort !== false;
    const arrow = el('span', { class: 'dt-arrow' }, '');
    arrows.push(arrow);
    const th = el(
      'th',
      sortable ? { class: 'dt-sortable', onclick: () => cycleSort(t, i) } : {},
      [col.label ? el('span', {}, col.label) : '', sortable ? arrow : null],
    );
    if (col.align) th.style.textAlign = col.align;
    headCells.push(th);
    headRow.appendChild(th);
    filterRow.appendChild(el('th', {}, col.filter !== false ? columnFilter(t, i, col) : null));
  });
  return { headRow, filterRow, arrows, headCells, headCheckbox };
}

// A column with an enumerable value set (State, Type, …) gets a funnel that
// opens a checkbox list of its unique values - no need to know the !exclude
// syntax. Everything else keeps the free-text filter input.
function columnFilter(t, i, col) {
  if (col.filterChoices) return choiceFilter(t, i, col);
  return el('input', {
    class: 'dt-filter-input', type: 'text', value: t.filters[i],
    placeholder: col.filterPlaceholder || 'filter', 'aria-label': `Filter ${col.label}`,
    title: col.filterMatch ? undefined : 'comma = match any (active, resolved); ! = exclude (!closed)',
    oninput: (e) => { t.filters[i] = e.target.value.trim().toLowerCase(); commit(t); },
  });
}

/** A filter changed: back to the first page, kept, drawn. */
function commit(t) {
  t.page = 0;
  saveState(t);
  t.render();
}

// ── The toolbar and the pager ──

function chrome(t) {
  // The count doubles as a shortcut to the pagination setting.
  const count = t.opts.onCountClick
    ? el('button', { type: 'button', class: 'dt-count dt-count-link', title: 'Change rows per page', onclick: t.opts.onCountClick })
    : el('span', { class: 'dt-count' }, '');
  const clearLink = el('a', {
    class: 'dt-clear', href: '#', onclick: (e) => { e.preventDefault(); resetFilters(t); },
  }, 'Clear');
  // "N selected" + a clear-selection link, shown above the table when selecting.
  const selCount = el('span', { class: 'dt-selected' }, '');
  const selClear = el('a', {
    class: 'dt-sel-clear', href: '#', onclick: (e) => { e.preventDefault(); t.selected.clear(); t.render(); },
  }, 'clear');
  const toolbar = el('div', { class: 'dt-toolbar' }, [
    // Selection count + clear lead the toolbar (before Rule Breaks etc.); both are
    // hidden when nothing is selected so they add no leading gap.
    selCount, selClear, ...(t.opts.toolbar || []), el('span', { class: 'dt-spacer' }), count, clearLink,
  ]);
  // Pager (only shown when there's more than one page).
  const prevBtn = el('button', { class: 'btn btn-ghost dt-page-btn', onclick: () => { if (t.page > 0) { t.page--; t.render(); } } }, '‹ Prev');
  const nextBtn = el('button', { class: 'btn btn-ghost dt-page-btn', onclick: () => { t.page++; t.render(); } }, 'Next ›');
  const pageLabel = el('span', { class: 'dt-page-label' }, '');
  const pager = el('div', { class: 'dt-pager' }, [prevBtn, pageLabel, nextBtn]);
  return { count, clearLink, selCount, selClear, toolbar, prevBtn, nextBtn, pageLabel, pager };
}

// ── What's shown ──

function valueOf(col, row) {
  return col.value ? col.value(row) : '';
}

// The choice value(s) of a row for a column. Multi-value columns (e.g. Tags)
// supply `col.choiceValues: (row) => [...]`; single-value columns fall back to the
// sort/filter `value`. An empty result collapses to [''] so blank/untagged rows are
// still representable + filterable.
function choiceValuesOf(col, row) {
  const raw = col.choiceValues ? col.choiceValues(row) : [valueOf(col, row)];
  const arr = (Array.isArray(raw) ? raw : [raw]).map((v) => String(v ?? '').trim());
  return arr.length ? arr : [''];
}

/** The rows `t` shows, all pages: the caller's predicate, then the column
 *  filters and choices, then the sort. */
export function shownRows(t) {
  let out = t.rows;
  if (t.opts.predicate) out = out.filter(t.opts.predicate);
  const { columns, filters, choiceSel } = t;
  const active = filters.map((f, i) => (f ? i : -1)).filter((i) => i >= 0);
  if (active.length) {
    out = out.filter((row) => active.every((i) => {
      const col = columns[i];
      // A column may define its own match (e.g. multi-term AND, keywords);
      // otherwise use the default OR/negation match on its display value.
      return col.filterMatch
        ? col.filterMatch(row, filters[i])
        : matchesFilter(String(valueOf(col, row) ?? '').toLowerCase(), filters[i]);
    }));
  }
  // Checkbox (choice) filters: keep a row if ANY of its value(s) for the column is
  // in that column's allow-set (so a multi-tag item matches if it has a picked tag).
  const activeChoice = choiceSel.map((s, i) => (s != null ? i : -1)).filter((i) => i >= 0);
  if (activeChoice.length) {
    out = out.filter((row) => activeChoice.every((i) =>
      choiceValuesOf(columns[i], row).some((v) => choiceSel[i].has(v.toLowerCase()))));
  }
  return t.sortIndex == null ? out : sorted(out, columns[t.sortIndex], t.sortDir);
}

function sorted(rows, col, dir) {
  const numeric = col.sort === 'number';
  return rows.slice().sort((a, b) => {
    let av = valueOf(col, a);
    let bv = valueOf(col, b);
    if (numeric) {
      av = Number(av); bv = Number(bv);
      if (Number.isNaN(av)) return 1;      // missing values sort last
      if (Number.isNaN(bv)) return -1;
      return (av - bv) * dir;
    }
    return String(av ?? '').toLowerCase().localeCompare(String(bv ?? '').toLowerCase()) * dir;
  });
}

function cycleSort(t, i) {
  if (t.sortIndex === i) {
    if (t.sortDir === 1) t.sortDir = -1;        // asc -> desc
    else { t.sortIndex = null; t.sortDir = 1; } // desc -> unsorted
  } else { t.sortIndex = i; t.sortDir = 1; }    // new column -> asc
  saveState(t);
  t.render();
}

function resetFilters(t) {
  // Clears filters + choice selections; leaves the sort alone (that's what the
  // column header toggles, and users expect "Clear" to mean "clear the filters").
  t.filters.fill('');
  t.choiceSel.fill(null);
  t.ui.filterRow.querySelectorAll('.dt-filter-input').forEach((inp) => { inp.value = ''; });
  t.choiceSync.forEach((fn) => fn());
  commit(t);
}

function anyFilterActive(t) {
  return t.filters.some((f) => f) || t.choiceSel.some((s) => s != null) || t.sortIndex != null;
}

// ── Cross-refresh persistence (no-op unless opts.persist is set) ──
// Selection + page are intentionally NOT persisted (they're tied to a specific
// data snapshot).

// Whether the view deviates from its pristine defaults (any filter, any choice
// selection, or a sort other than the configured initial one). Drives whether the
// persisted entry is worth keeping - a plain default view stores nothing.
function hasNonDefaultState(t) {
  if (t.filters.some((f) => f)) return true;
  if (t.choiceSel.some((s) => s != null)) return true;
  const initIdx = t.opts.initialSort?.index ?? null;
  const initDir = t.opts.initialSort?.dir ?? 1;
  return t.sortIndex !== initIdx || (t.sortIndex != null && t.sortDir !== initDir);
}

function saveState(t) {
  if (!t.persist) return;
  // Nothing to remember once the view is back to defaults - drop the entry so we
  // don't leave empty state lying around (and so `loadState` stays cheap).
  t.persist.setJson(hasNonDefaultState(t) ? {
    v: 1,
    cols: t.columns.length, // guard: ignore a stale entry if the columns changed
    filters: t.filters,
    choice: t.choiceSel.map((s) => (s == null ? null : [...s])),
    sort: t.sortIndex == null ? null : { index: t.sortIndex, dir: t.sortDir },
  } : null);
}

function loadState(t) {
  if (!t.persist) return;
  const data = t.persist.getJson();
  const n = t.columns.length;
  if (!data || data.cols !== n) return;
  if (Array.isArray(data.filters) && data.filters.length === n) {
    data.filters.forEach((f, i) => { t.filters[i] = String(f || ''); });
  }
  if (Array.isArray(data.choice) && data.choice.length === n) {
    data.choice.forEach((c, i) => { t.choiceSel[i] = Array.isArray(c) ? new Set(c) : null; });
  }
  if (data.sort && Number.isInteger(data.sort.index) && data.sort.index < n) {
    t.sortIndex = data.sort.index;
    t.sortDir = data.sort.dir === -1 ? -1 : 1;
  }
}

// ── Choice filters ──

// The distinct values of a choice column, from the CURRENT data (so it tracks
// setRows). Keyed by lower-case; blanks collapse to one "(blank)" entry.
function uniqueValues(col, rows) {
  const map = new Map(); // lower -> display
  for (const row of rows) {
    for (const raw of choiceValuesOf(col, row)) {
      const low = raw.toLowerCase();
      if (!map.has(low)) map.set(low, raw === '' ? '(blank)' : raw);
    }
  }
  return [...map.entries()]
    .map(([low, display]) => ({ low, display }))
    .sort((a, b) => a.display.localeCompare(b.display));
}

// A funnel button that toggles a checkbox dropdown of the column's unique values.
// The panel is fixed-positioned on <body> so the table-wrap's overflow can't clip
// it; it closes on outside click, Escape, or scroll.
function choiceFilter(t, i, col) {
  const btn = el('button', {
    type: 'button', class: 'dt-filter-btn', title: `Filter ${col.label}`,
    'aria-label': `Filter ${col.label}`, html: FUNNEL_SVG,
  });
  const holder = el('div', { class: 'dt-choice' }, btn);
  let panel = null;
  const close = () => {
    if (!panel) return;
    panel.remove(); panel = null;
    document.removeEventListener('click', onDoc, true);
    document.removeEventListener('keydown', onKey, true);
    window.removeEventListener('scroll', onScroll, true);
    window.removeEventListener('resize', close);
  };
  const onDoc = (e) => {
    if (holder.contains(e.target)) return;         // the funnel itself
    if (panel && panel.contains(e.target)) return; // clicks inside the dropdown
    close();
  };
  // Close only on PAGE/table scroll (the fixed panel would float away) - NOT when
  // scrolling the dropdown's own value list.
  const onScroll = (e) => { if (!panel || !panel.contains(e.target)) close(); };
  const onKey = (e) => { if (e.key === 'Escape') close(); };
  btn.addEventListener('click', (e) => {
    e.stopPropagation();
    if (panel) { close(); return; }
    panel = choicePanel(t, i, col);
    document.body.appendChild(panel);
    const r = btn.getBoundingClientRect();
    const width = panel.offsetWidth || 200;
    panel.style.top = `${Math.round(r.bottom + 4)}px`;
    panel.style.left = `${Math.round(Math.max(8, Math.min(r.left, window.innerWidth - width - 8)))}px`;
    panel.querySelector('.dt-choice-search')?.focus();
    document.addEventListener('click', onDoc, true);
    document.addEventListener('keydown', onKey, true);
    window.addEventListener('scroll', onScroll, true);
    window.addEventListener('resize', close);
  });
  const sync = () => btn.classList.toggle('dt-filter-btn-on', t.choiceSel[i] != null);
  sync();
  t.choiceSync.push(sync);
  return holder;
}

function choicePanel(t, i, col) {
  const values = uniqueValues(col, t.rows);
  const allowed = (low) => t.choiceSel[i] == null || t.choiceSel[i].has(low);
  const panel = el('div', { class: 'dt-choice-panel', onclick: (e) => e.stopPropagation() });
  const childCbs = [];
  const allCb = el('input', { type: 'checkbox', class: 'dt-check' });
  const refreshAll = () => {
    const n = values.filter((v) => allowed(v.low)).length;
    allCb.checked = n === values.length;
    allCb.indeterminate = n > 0 && n < values.length;
  };
  allCb.addEventListener('change', () => {
    t.choiceSel[i] = allCb.checked ? null : new Set(); // all vs none
    childCbs.forEach((cb) => { cb.checked = allCb.checked; });
    allCb.indeterminate = false;
    commit(t);
  });
  const list = el('div', { class: 'dt-choice-list' });
  const optRows = values.map((v) => {
    const cb = el('input', { type: 'checkbox', class: 'dt-check' });
    cb.checked = allowed(v.low);
    cb.addEventListener('change', () => {
      const s = t.choiceSel[i] == null ? new Set(values.map((x) => x.low)) : t.choiceSel[i];
      if (cb.checked) s.add(v.low); else s.delete(v.low);
      // Full set == no filter (null); keeps the funnel un-highlighted when all are on.
      t.choiceSel[i] = s.size === values.length ? null : s;
      refreshAll();
      commit(t);
    });
    childCbs.push(cb);
    const label = el('label', { class: 'dt-choice-opt' }, [cb, el('span', {}, v.display)]);
    list.appendChild(label);
    return { el: label, text: v.display.toLowerCase() };
  });
  // A search box for long value lists (many assignees / tags) - filters which
  // checkboxes are shown; it doesn't change what's selected.
  if (values.length > 10) {
    panel.appendChild(el('input', {
      class: 'dt-choice-search', type: 'text', placeholder: 'search…', 'aria-label': 'Search values',
      oninput: (e) => {
        const q = e.target.value.trim().toLowerCase();
        for (const o of optRows) o.el.style.display = (!q || o.text.includes(q)) ? '' : 'none';
      },
    }));
  }
  panel.appendChild(el('label', { class: 'dt-choice-opt dt-choice-all' }, [allCb, el('span', {}, 'Select all')]));
  panel.appendChild(el('div', { class: 'dt-choice-sep' }));
  panel.appendChild(list);
  refreshAll();
  return panel;
}

// ── Cell rendering + inline editing ──

function cellContent(col, row) {
  return col.render ? col.render(row) : String(valueOf(col, row) ?? '');
}

// (Re)fill a cell from its column's render. Used on first paint and after an
// edit commits/cancels.
/** A cell's content. An editable one's, or the row's first when the row
 *  opens (`open`), is a button, so a keyboard, remote or pad reaches it,
 *  unless it holds controls of its own. */
function setCell(td, col, row, open = null) {
  clear(td);
  td.classList.remove('dt-saving');
  const c = cellContent(col, row);
  const nodes = (Array.isArray(c) ? c : [c]).filter((k) => k != null)
    .map((k) => (typeof k === 'string' ? document.createTextNode(k) : k));
  const hasControls = nodes.some((k) => k.nodeType === 1 && (k.matches(CONTROLS) || k.querySelector(CONTROLS)));
  if ((col.edit || open) && !hasControls) {
    // An editable cell's button opens its editor by the cell's own click.
    td.appendChild(col.edit
      ? el('button', { type: 'button', class: 'dt-cell-btn' }, nodes)
      : el('button', { type: 'button', class: 'dt-cell-btn row-open', onclick: () => open(row) }, nodes));
  } else {
    td.append(...nodes);
  }
}

// Make an editable cell enter edit mode on click (a `<select>` for `select`
// columns, a chip editor for `chips`). Clicks here stop propagation so they
// don't also toggle row selection.
function makeEditable(td, col, row) {
  td.classList.add('dt-editable');
  if (!td.title) td.title = 'Click to edit';
  td.addEventListener('click', (e) => {
    if (e.target.closest('a') || td.querySelector('.dt-editor')) return;
    e.stopPropagation();
    if (col.edit.type === 'select') openSelectEditor(td, col, row);
    else if (col.edit.type === 'chips') openChipsEditor(td, col, row);
  });
}

async function runCommit(td, col, row, value) {
  clear(td).appendChild(el('span', { class: 'muted' }, 'Saving…'));
  td.classList.add('dt-saving');
  try {
    await col.edit.commit(row, value);
  } catch (err) {
    toast('Update failed: ' + (err?.message || err), true);
  }
  setCell(td, col, row); // reflects the (possibly-changed) row, or reverts
}

function openSelectEditor(td, col, row) {
  const cfg = col.edit;
  const cur = cfg.get ? cfg.get(row) : valueOf(col, row);
  const options = typeof cfg.options === 'function' ? cfg.options(row) : (cfg.options || []);
  const all = (!cur || options.includes(cur)) ? options : [cur, ...options];
  const sel = el('select', { class: 'dt-editor dt-editor-select' });
  all.forEach((o) => {
    const opt = el('option', { value: o }, o);
    if (o === cur) opt.selected = true;
    sel.appendChild(opt);
  });
  clear(td).appendChild(sel);
  sel.focus();
  let settled = false;
  sel.addEventListener('change', () => {
    if (settled) return;
    settled = true;
    if (sel.value === cur) setCell(td, col, row);
    else runCommit(td, col, row, sel.value);
  });
  sel.addEventListener('blur', () => { if (!settled) { settled = true; setCell(td, col, row); } });
  sel.addEventListener('keydown', (e) => { if (e.key === 'Escape') { e.stopPropagation(); settled = true; setCell(td, col, row); } });
}

function openChipsEditor(td, col, row) {
  const cfg = col.edit;
  const cur = (cfg.get ? cfg.get(row) : []).slice();
  const list = el('div', { class: 'dt-chip-list' });
  const drawChips = () => {
    clear(list);
    cur.forEach((tag, i) => list.appendChild(el('span', { class: 'tag dt-chip-edit' }, [
      tag, el('button', { type: 'button', class: 'dt-chip-x', onclick: (e) => { e.stopPropagation(); cur.splice(i, 1); drawChips(); } }, '×'),
    ])));
  };
  const input = el('input', { class: 'dt-chip-input', type: 'text', placeholder: cfg.placeholder || 'add tag…' });
  const dataList = suggestionList(input, typeof cfg.suggestions === 'function' ? cfg.suggestions(row) : cfg.suggestions);
  const addTag = () => {
    const v = input.value.trim();
    if (v && !cur.some((x) => x.toLowerCase() === v.toLowerCase())) { cur.push(v); drawChips(); }
    input.value = '';
  };
  let settled = false;
  const cancel = () => { if (!settled) { settled = true; setCell(td, col, row); } };
  const save = () => { if (settled) return; addTag(); settled = true; runCommit(td, col, row, cur); };
  input.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') { e.preventDefault(); addTag(); }
    else if (e.key === 'Escape') { e.stopPropagation(); cancel(); }
  });
  drawChips();
  // Stop clicks inside the editor from bubbling to the cell's open-on-click
  // listener - without this, Save/Cancel remove the editor and the same click
  // then re-opens it (Cancel would appear to do nothing).
  const editor = el('div', { class: 'dt-editor dt-editor-chips', onclick: (e) => e.stopPropagation() }, [
    list,
    el('div', { class: 'dt-chip-controls' }, [
      input,
      dataList,
      el('button', { type: 'button', class: 'btn btn-primary btn-xs', onclick: (e) => { e.stopPropagation(); save(); } }, 'Save'),
      el('button', { type: 'button', class: 'btn btn-xs', onclick: (e) => { e.stopPropagation(); cancel(); } }, 'Cancel'),
    ]),
  ]);
  clear(td).appendChild(editor);
  input.focus();
}

// Optional autocomplete from a "good data" list (e.g. sanctioned tags), for
// `input`: null for none. A native <datalist> keeps freetext fully available -
// it only suggests.
function suggestionList(input, suggestions) {
  if (!suggestions || !suggestions.length) return null;
  const id = 'dt-dl-' + Math.random().toString(36).slice(2);
  const dataList = el('datalist', { id });
  suggestions.forEach((s) => dataList.appendChild(el('option', { value: s })));
  input.setAttribute('list', id);
  return dataList;
}

// ── Selection ──

// Header checkbox: select or clear every currently-filtered row (all pages).
function toggleAll(t) {
  const keys = t.lastShown.map(t.keyOf);
  const allSelected = keys.length > 0 && keys.every((k) => t.selected.has(k));
  if (allSelected) keys.forEach((k) => t.selected.delete(k));
  else keys.forEach((k) => t.selected.add(k));
  t.render();
}

function toggleRow(t, key, on) {
  if (on) t.selected.add(key); else t.selected.delete(key);
  updateSelectionUI(t);
}

// Selection count + clear link + header checkbox state (checked/indeterminate).
function updateSelectionUI(t) {
  if (!t.selectable) return;
  const { selected, ui } = t;
  ui.selCount.textContent = selected.size ? `${selected.size} selected` : '';
  // Hide both when nothing is selected so they add no leading gap before the toggles.
  ui.selCount.style.display = selected.size ? '' : 'none';
  ui.selClear.style.display = selected.size ? '' : 'none';
  const keys = t.lastShown.map(t.keyOf);
  const inSel = keys.filter((k) => selected.has(k)).length;
  if (ui.headCheckbox) {
    ui.headCheckbox.checked = keys.length > 0 && inSel === keys.length;
    ui.headCheckbox.indeterminate = inSel > 0 && inSel < keys.length;
  }
  // Let the host view react (e.g. show a bulk-action bar) to selection changes.
  if (typeof t.opts.onSelectionChange === 'function') t.opts.onSelectionChange(selected.size);
}

// ── Drawing ──

function render(t) {
  const { ui } = t;
  ui.arrows.forEach((arrow, i) => {
    arrow.textContent = t.sortIndex === i ? (t.sortDir === 1 ? ' ▲' : ' ▼') : '';
    ui.headCells[i].classList.toggle('dt-active', t.sortIndex === i);
  });
  const shown = shownRows(t);
  t.lastShown = shown;
  const total = shown.length;

  // Paginate the filtered+sorted set. pageSize 0 = all on one page.
  const { pageSize } = t;
  const pageCount = pageSize ? Math.max(1, Math.ceil(total / pageSize)) : 1;
  t.page = Math.max(0, Math.min(t.page, pageCount - 1));
  const start = pageSize ? t.page * pageSize : 0;
  const pageRows = pageSize ? shown.slice(start, start + pageSize) : shown;

  clear(ui.tbody);
  for (const row of pageRows) ui.tbody.appendChild(bodyRow(t, row));
  // Empty state: keep the table (and its per-column filter inputs) on screen
  // so the user can adjust a query that filtered everything out - just show a
  // placeholder row in the body instead of removing the whole table.
  if (!total) {
    const colspan = t.columns.length + (t.selectable ? 1 : 0);
    ui.tbody.appendChild(el('tr', { class: 'dt-empty-row' },
      el('td', { class: 'empty dt-empty-cell', colspan: String(colspan) }, t.opts.emptyText || 'No matching rows.')));
  }

  // Count: "a-b of Y" when paginated + filtered, else the shown/total shape.
  const all = t.rows.length;
  const filtered = total !== all;
  if (pageSize && total > pageSize) {
    ui.count.textContent = `${start + 1}–${start + pageRows.length} of ${total}${filtered ? ` (of ${all})` : ''}`;
  } else {
    ui.count.textContent = filtered ? `${total} of ${all}` : `${all}`;
  }
  ui.clearLink.style.display = anyFilterActive(t) ? '' : 'none';
  t.choiceSync.forEach((fn) => fn()); // keep funnel highlight in sync with state

  // Pager visibility + state.
  ui.pager.style.display = pageCount > 1 ? '' : 'none';
  ui.pageLabel.textContent = `Page ${t.page + 1} of ${pageCount}`;
  ui.prevBtn.disabled = t.page <= 0;
  ui.nextBtn.disabled = t.page >= pageCount - 1;

  updateSelectionUI(t);
  // Let a caller mirror the shown/total count in its own (lifted) toolbar.
  if (typeof t.opts.onRender === 'function') t.opts.onRender(t.lastShown.length, all);
}

/** One row of the body: its checkbox when selecting, then its cells. */
function bodyRow(t, row) {
  const tr = el('tr');
  if (t.selectable) {
    const key = t.keyOf(row);
    const mark = (on) => tr.classList.toggle('dt-row-selected', on);
    const cb = el('input', {
      type: 'checkbox', class: 'dt-check',
      onchange: (e) => { toggleRow(t, key, e.target.checked); mark(e.target.checked); },
    });
    cb.checked = t.selected.has(key);
    if (t.selected.has(key)) tr.classList.add('dt-row-selected');
    tr.appendChild(el('td', { class: 'dt-check-cell' }, cb));
    // Clicking anywhere on the row toggles selection too - but let real
    // controls inside the row (links, buttons, the checkbox) work normally.
    tr.classList.add('dt-selectable-row');
    tr.addEventListener('click', (e) => {
      if (e.target.closest(CONTROLS)) return;
      const on = !t.selected.has(key);
      toggleRow(t, key, on);
      cb.checked = on;
      mark(on);
    });
  }
  t.columns.forEach((col, i) => {
    const td = el('td', col.class ? { class: col.class } : {});
    if (col.align) td.style.textAlign = col.align;
    setCell(td, col, row, i === 0 ? t.opts.onRowClick : null);
    if (col.edit) makeEditable(td, col, row);
    tr.appendChild(td);
  });
  return tr;
}
