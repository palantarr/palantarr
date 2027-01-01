// The library plugin's view. In-app, it uses the app's look
// (its classes); everything goes through the host API, `this.palantarr`.
//
//   #view?plugin=library&id=library              every media type's items
//   #view?plugin=library&id=library&type=<id>    one media type's, and what's
//                                                coming up for it
//   ...&shelf=<id>                              one of its shelves (shelves.js)
//   ...&q=<query>                                filtered by a query (words and
//                                                `genre:horror` terms), over
//                                                every media type at the root
//   ...&filter.<field>=<value>                   filtered to a field's value
//   ...&group=<field>                            grouped by a field
//
// One view for both: the server cuts the merged library into pages,
// filtered, sorted and grouped (host.libraryPage), with how many items of
// each media type and plugin, and each filterable field's values. The root
// also filters by media type and plugin, and offers the fields its types
// share. What's chosen is kept per media type (or for the root), for the
// user in this browser. A phone-width screen shows the type chips, the title
// box and a Filters button counting what's set; the button shows the rest.

const AHEAD_DAYS = 92;
const PAGE = 100;

const STYLE = `
.lib-size { width: 96px; accent-color: var(--accent-primary); }
.lib-options { display: flex; flex-wrap: wrap; gap: 8px 16px; align-items: center; }
.lib-options[hidden] { display: none; }
.dt-toolbar .lib-filters, .dt-toolbar .lib-narrow { display: none; }
@media (max-width: 640px) {
  .chips .lib-wide, .dt-toolbar .lib-wide { display: none; }
  .dt-toolbar .lib-filters, .dt-toolbar .lib-narrow { display: inline-flex; }
  /* The number shown keeps a line under the button, above what it shows. */
  .dt-toolbar > .dt-spacer { display: none; }
  .dt-toolbar > .lib-count { order: 1; flex-basis: 100%; }
  .dt-toolbar > .lib-extra { order: 2; }
  .lib-toolbar:not([data-filters="open"]) .lib-extra { display: none; }
}
`;

// The host API's helpers (palantarr.el, .fieldText, .typeColour,
// .localDay, .termText), set as a screen connects.
let el;
let text;
let colour;
let iso;
let termText;

/** The ways a library is shown. */
const VIEWS = [['covers', 'Covers'], ['list', 'List'], ['table', 'Table']];
/** The covers' least widths, in pixels, smallest first: the slider's steps. */
const SIZES = [80, 104, 128, 160, 200, 260, 340];
const USUAL_SIZE = 2;

/** The most suggestions the search box lists. */
const SUGGESTED = 12;
/** The prefix of the user's own tags. */
const OWN_TAG = 'tag';

const itemKey = (i) => `${i.plugin}:${i.media_type}:${i.id}`;
const numeric = (f) => f.kind === 'number' || f.kind === 'rating';

// What's chosen, per media type (or `*` for the root): kept for the user
// as `state.<scope>` (palantarr.storage).
const stateSlot = (host, scope) => (host.storage ? host.storage(`state.${scope}`) : null);
function loadState(slot, root) {
  const base = { view: 'covers', size: USUAL_SIZE, titles: true, hidden: [], hiddenShelves: [], q: '', have: '', filters: {}, shelf: '', sort: 'title', dir: 'asc', shelfSort: '', shelfDir: 'asc', group: root ? 'media_type' : '', types: [], plugin: '', mode: 'library' };
  const state = { ...base, ...((slot && slot.getJson()) || {}) };
  if (root || (state.mode !== 'library' && state.mode !== 'coming')) state.mode = 'library';
  if (!VIEWS.some(([v]) => v === state.view)) state.view = base.view;
  if (!SIZES[state.size]) state.size = base.size;
  for (const list of ['hidden', 'hiddenShelves']) if (!Array.isArray(state[list])) state[list] = base[list];
  return state;
}
function saveState(slot, s) {
  if (slot) slot.setJson(s);
}
function formatComingDate(e) {
  return new Date(e.at).toLocaleDateString(undefined, { weekday: 'short', day: 'numeric', month: 'short', ...(e.all_day ? { timeZone: 'UTC' } : {}) });
}

/** Nothing chosen of what narrows a library. */
const EVERYTHING = { q: '', have: '', filters: {}, shelf: '', types: [], plugin: '', mode: 'library' };

/** What the route's `params` narrow a library to by its fields
 *  (`filter.<field>`, with any `q`) and group it by (`group`): that alone,
 *  as its state; null, neither. */
function browsed(params) {
  const filters = Object.fromEntries(Object.entries(params).filter(([k, v]) => k.startsWith('filter.') && v).map(([k, v]) => [k.slice(7), String(v)]));
  if (!Object.keys(filters).length && !params.group) return null;
  return { ...EVERYTHING, q: String(params.q || ''), filters, ...(params.group ? { group: String(params.group) } : {}) };
}

/** A shelf's own order, until it's sorted. */
const LATEST = { shelfSort: '', shelfDir: 'asc' };

class LibraryView extends HTMLElement {
  async connectedCallback() {
    el = this.palantarr.el;
    text = this.palantarr.fieldText;
    colour = this.palantarr.typeColour;
    iso = this.palantarr.localDay;
    termText = this.palantarr.termText;
    const host = this.palantarr;
    const params = host.params || {};
    this.type = params.type ? String(params.type) : null;
    this.open = params.open ? String(params.open) : null;
    this.replaceChildren(el('div', { class: 'muted', text: 'Loading…' }));
    try {
      this.types = await host.mediaTypes();
    } catch (error) {
      this.replaceChildren(host.failed("Couldn't load the media types", error, () => this.connectedCallback()));
      return;
    }
    try {
      [this.drawing, this.shelving] = await Promise.all([host.module('items.js'), host.module('shelves.js')]);
    } catch (error) {
      this.replaceChildren(host.failed("Couldn't load the library's covers, list and shelves", error, () => this.connectedCallback()));
      return;
    }
    host.injectStyle('library', this.drawing.STYLE + this.shelving.STYLE + STYLE);
    const t = this.type && this.types.find((x) => x.id === this.type);
    if (this.type && !t) {
      this.replaceChildren(el('div', { class: 'card' }, [el('h2', { text: 'Not offered right now' }),
        el('p', { class: 'muted', text: `No live plugin offers "${this.type}". It may have stopped: see Plugins and the Doctor.` })]));
      return;
    }
    if (!this.types.length) {
      this.replaceChildren(el('div', { class: 'empty-state' }, [el('h3', { text: 'No media yet' }),
        el('div', { text: 'palantarr knows no kind of media by itself: add a plugin and its media types appear here.' })]));
      return;
    }
    this.mediaType = t || null;
    this.kept = stateSlot(host, this.type || '*');
    this.state = loadState(this.kept, !this.type);
    // A query in the route (a tag's link) is what's shown: over every media
    // type at the root, nothing else chosen.
    const by = browsed(params);
    if (by) {
      // Shown for this visit: the library keeps what was chosen in it.
      this.own = Object.fromEntries(Object.keys(by).map((k) => [k, this.state[k]]));
      this.state = { ...this.state, ...by };
    } else if (params.q != null) {
      this.state = { ...this.state, ...EVERYTHING, q: String(params.q) };
      this.keep();
    }
    this.shelves = new this.shelving.Shelves(host, this);
    const own = this.shelves.load();
    if (params.shelf) {
      await own;
      const chosen = this.shelves.filters(String(params.shelf));
      if (chosen) this.state = { ...this.state, ...chosen, ...LATEST, mode: 'library' };
      this.keep();
    }
    this.terms = [];
    this.userTags = [];
    this.comingEntries = null;
    this.head = el('div', { class: 'muted text-sm mb-10', tabindex: '-1' });
    this.notices = el('div');
    this.failed = { library: [], shelves: [], coming: [] };
    // Reads beside the page's own that failed: each one's notice.
    this.readErrors = {};
    this.facetBar = el('div');
    this.toolbar = el('div', { class: 'lib-toolbar' });
    this.options = el('div', { class: 'card lib-options mb-12', role: 'group', 'aria-label': 'View options', hidden: true });
    this.list = el('div');
    this.more = el('div', { class: 'mt-12' });
    this.replaceChildren(this.head, this.notices, this.facetBar, this.toolbar, this.options, this.shelves.rows, this.list, this.more);
    this.drawLook();
    // The plugins' names fill in when they come: nothing waits for them.
    this.names = {};
    this.drawHead(t);
    this.loadNames(t);
    this.loadUserTags();
    if (this.state.mode === 'coming' && t) {
      this.reloadComing();
    } else if (t && !(t.services || []).includes('library')) {
      this.drawToolbar(null);
      this.list.replaceChildren(el('div', { class: 'notice', text: `No plugin offering ${t.name} has a library to show: switch to Coming up above.` }));
    } else {
      this.reload();
    }
    if (this.open) this.openLinked(this.open);
  }

  /** What's chosen, kept: but for what the route chose (`own`, what was
   *  kept in its place). */
  keep() { saveState(this.kept, { ...this.state, ...this.own }); }

  /** The plugins' names, filled in where they're shown when they come. */
  loadNames(t) {
    this.palantarr.pluginNames().then((names) => {
      this.names = names;
      this.drawHead(t);
      if (this.state.mode === 'coming') {
        this.drawNotices();
        for (const cell of this.list.querySelectorAll('[data-plugin]')) cell.textContent = this.names[cell.dataset.plugin] || cell.dataset.plugin;
      } else if (this.page) {
        this.drawNamed(this.page);
        this.drawToolbar(this.page);
      }
    }, (error) => this.readFailed('plugin names', "Couldn't load the plugins' names", error, () => this.loadNames(t)));
  }

  /** The user's own tags, offered for `tag:` as they're typed. */
  loadUserTags() {
    this.palantarr.userTags().then((answer) => { this.userTags = (answer && answer.tags) || []; },
      (error) => this.readFailed('your tags', "Couldn't load your tags", error, () => this.loadUserTags()));
  }

  /** The item `open=` names (`<plugin>:<type>:<id>`), in the inspector:
   *  asked for by its key, so it needn't be on the page shown. */
  async openLinked(key) {
    let page;
    try {
      page = await this.palantarr.libraryPage({ key, limit: 1 });
    } catch (error) {
      this.readFailed('linked item', "Couldn't open the linked item", error, () => this.openLinked(key));
      return;
    }
    const item = page.rows.find((r) => itemKey(r) === key);
    if (item) this.palantarr.showItem(item);
    else this.palantarr.toast("The linked item isn't in the library (now)", true);
  }

  drawHead(t) {
    this.head.textContent = t
      ? `${t.name} · from ${(t.plugins || []).map((p) => this.names[p] || p).join(', ')}`
      : 'Every media type, from every plugin with a library';
  }

  /** The sources that didn't answer, once for the page: its sections
   *  (the library, what's coming up) each say theirs, and a source failing
   *  both is named once. Then the reads beside the page's that failed. */
  drawNotices() {
    const seen = new Set();
    const failures = [...this.failed.library, ...this.failed.shelves, ...this.failed.coming].filter((f) => !seen.has(f.plugin) && seen.add(f.plugin));
    this.notices.replaceChildren(...[this.palantarr.unanswered(failures, (id) => this.names[id] || id)].filter(Boolean),
      ...Object.values(this.readErrors));
  }

  /** A read beside the page's (`what`) failed: logged, and `message` shown
   *  with the page's notices, with a Retry calling `retry`. */
  readFailed(what, message, error, retry) {
    this.readErrors[what] = this.palantarr.failed(message, error, () => {
      delete this.readErrors[what];
      this.drawNotices();
      retry();
    });
    this.drawNotices();
  }

  /** What names plugins: what didn't answer, the plugin choice, and a
   *  table's From column. */
  drawNamed(page) {
    this.failed.library = page.failures || [];
    this.drawNotices();
    this.drawFacets(page);
    for (const cell of this.list.querySelectorAll('[data-plugin]')) cell.textContent = this.names[cell.dataset.plugin] || cell.dataset.plugin;
  }

  typeOf(id) { return this.types.find((t) => t.id === id) || { id, name: id }; }

  typeIcon(id, size) { return this.drawing.typeIcon(el, colour, this.typeOf(id), size); }

  /** The fields offered: the type's own; at the root, those its media types
   *  share (in at least two, or all of one when one is chosen). */
  offered(fields) {
    if (this.type) return fields;
    const inScope = this.state.types.length ? this.types.filter((t) => this.state.types.includes(t.id)) : this.types;
    const count = new Map();
    for (const t of inScope) for (const f of t.fields || []) count.set(f.id, (count.get(f.id) || 0) + 1);
    const need = inScope.length > 1 ? 2 : 1;
    return fields.filter((f) => (count.get(f.id) || 0) >= need);
  }

  query(offset) {
    const { sort, dir } = this.order();
    const { group } = this.state;
    return {
      ...this.shelving.filtersAsked(this.type, this.state),
      ...(sort ? { sort, dir } : {}),
      ...(group ? { group } : {}),
      limit: PAGE,
      offset,
    };
  }

  /** How it's sorted: a shelf in its own order (the latest first, `sort`
   *  none) until it's sorted otherwise, the library's own order kept. */
  order() {
    const s = this.state;
    return s.shelf ? { sort: s.shelfSort, dir: s.shelfDir } : { sort: s.sort, dir: s.dir };
  }

  orderBy({ sort, dir }) { this.set(this.state.shelf ? { shelfSort: sort, shelfDir: dir } : { sort, dir }); }

  // --- What its shelves (shelves.js) ask of it ---

  shelvesFailed(failures) {
    this.failed.shelves = failures;
    this.drawNotices();
  }

  /** A shelf's filters set, in the view chosen. Its row goes with the
   *  button used, so the page's head takes the focus. */
  choose(filters) {
    this.set({ ...filters, ...LATEST, mode: 'library' });
    this.head.focus();
  }

  hide(id, hidden) {
    const others = this.state.hiddenShelves.filter((x) => x !== id);
    this.look({ hiddenShelves: hidden ? [...others, id] : others });
    this.shelves.refresh();
  }

  covers(items) { return this.pictured(items, { ...this.shown(), as: 'covers' }); }

  /** The shelves above a library with nothing chosen in it, by its route
   *  neither (a grouping). */
  showShelves() {
    const grouped = !!this.own && 'group' in this.own;
    this.shelves.show(this.state.mode === 'library' && !grouped && !this.shelving.filtered(this.state));
  }

  async reload() {
    // The latest asked for is what's shown, whichever answers last.
    const asked = (this.asked || 0) + 1;
    this.asked = asked;
    if (!this.page) this.list.replaceChildren(el('div', { class: 'muted', text: 'Loading…' }));
    const { page, error } = await this.fetch(0);
    if (asked !== this.asked) return;
    if (error) {
      this.list.replaceChildren(this.palantarr.failed("Couldn't load the library", error, () => this.reload()));
      this.more.replaceChildren();
      return;
    }
    this.lastGroup = undefined;
    this.page = page;
    this.drawNamed(page);
    this.drawToolbar(page);
    this.list.replaceChildren();
    this.append(page);
    this.showShelves();
  }

  /** A page of what's chosen from `offset`: `{ page }`, or `{ error }`. */
  async fetch(offset) {
    try {
      return { page: await this.palantarr.libraryPage(this.query(offset)) };
    } catch (error) {
      return { error };
    }
  }

  set(change) {
    const prevMode = this.state.mode;
    this.state = { ...this.state, ...change };
    if (!this.type) this.state.mode = 'library';
    this.keep();
    // At once: the toolbar is drawn again only once the list has come.
    this.countFilters();
    if (this.state.mode === 'coming' || this.shelving.filtered(this.state)) this.showShelves();
    if (this.state.mode === 'coming') {
      if (prevMode !== 'coming' || this.comingEntries === null) this.reloadComing();
      else this.renderComing();
      return;
    }
    if (this.mediaType && !(this.mediaType.services || []).includes('library')) {
      this.drawToolbar(null);
      this.list.replaceChildren(el('div', { class: 'notice', text: `No plugin offering ${this.mediaType.name} has a library to show: switch to Coming up above.` }));
      this.more.replaceChildren();
      return;
    }
    this.reload();
  }

  /** The root's media types and plugins, each with its count. */
  drawFacets(page) {
    if (this.type) return;
    const s = this.state;
    // A type chosen asks only its plugins: the chips keep the whole
    // library's counts, from when nothing was chosen.
    if (!s.types.length) this.allCounts = page.facets.media_types || {};
    const counts = this.allCounts || page.facets.media_types || {};
    const chip = (label, count, active, onclick, icon) => el('button', {
      type: 'button', class: 'chip' + (active ? ' active' : ''), onclick,
    }, [icon, label, el('span', { class: 'muted ml-4', text: String(count) })]);
    const total = Object.values(counts).reduce((a, b) => a + b, 0);
    const toggle = (id) => {
      const types = s.types.includes(id) ? s.types.filter((x) => x !== id) : [...s.types, id];
      this.set({ types, filters: {} });
    };
    this.facetBar.replaceChildren(el('div', { class: 'chips' }, [
      chip('Everything', total, !s.types.length, () => this.set({ types: [], filters: {} }), null),
      ...this.types.filter((t) => (t.services || []).includes('library')).map((t) =>
        chip(t.name, counts[t.id] || 0, s.types.includes(t.id), () => toggle(t.id), this.typeIcon(t.id))),
      this.pluginSelect(page, 'view-select lib-wide'),
    ]));
  }

  /** The root's choice of plugin: among the chips on a wide screen, behind
   *  the Filters button on a narrow one. */
  pluginSelect(page, cls) {
    const chosen = this.state.plugin;
    const plugins = Object.entries(page.facets.plugins || {});
    if (this.type || (plugins.length < 2 && !chosen)) return null;
    return el('select', { class: cls, 'aria-label': 'From', onchange: (e) => this.set({ plugin: e.target.value }) }, [
      el('option', { value: '', text: 'Every plugin' }),
      ...plugins.map(([p, n]) => el('option', { value: p, text: `${this.names[p] || p} (${n})`, ...(p === chosen ? { selected: '' } : {}) })),
    ]);
  }

  /** The filters set that narrow what's shown, each behind the Filters button
   *  on a narrow screen (the type chips and the title box stay in sight). */
  filterCount() {
    const s = this.state;
    if (s.mode === 'coming') return 0;
    return [s.have, s.shelf, this.type ? '' : s.plugin, ...Object.values(s.filters)].filter(Boolean).length;
  }

  /** The button showing a narrow screen's filters, sorting and view: one for
   *  the screen's life, so what's open stays open over a reload. */
  filtersButton() {
    if (!this.filtersToggle) {
      this.filtersToggle = el('button', {
        type: 'button', class: 'btn btn-xs lib-filters', 'aria-expanded': 'false', text: 'Filters',
        onclick: () => this.toggleFilters(),
      });
    }
    this.countFilters();
    return this.filtersToggle;
  }

  countFilters() {
    const count = this.filterCount();
    if (this.filtersToggle) this.filtersToggle.textContent = count ? `Filters (${count})` : 'Filters';
  }

  toggleFilters() {
    this.filtersOpen = !this.filtersOpen;
    this.filtersToggle.setAttribute('aria-expanded', String(this.filtersOpen));
    this.toolbar.setAttribute('data-filters', this.filtersOpen ? 'open' : 'closed');
  }

  /** A narrow screen's Clear, among what the button shows: every filter and
   *  the title typed. It goes once used, so the button takes its focus. */
  clearButton() {
    if (!this.filterCount() && !this.state.q) return null;
    const cleared = this.state.mode === 'coming' ? { q: '' } : { q: '', have: '', filters: {}, shelf: '', plugin: '' };
    return el('button', {
      type: 'button', class: 'btn btn-xs lib-narrow lib-extra', text: 'Clear',
      onclick: () => { this.filtersToggle.focus(); this.set(cleared); },
    });
  }

  modeSwitch() {
    if (!this.type) return null;
    const btn = (mode, label) => el('button', {
      type: 'button',
      class: 'chip' + (this.state.mode === mode ? ' active' : ''),
      'aria-pressed': String(this.state.mode === mode),
      onclick: () => { if (this.state.mode !== mode) this.set({ mode }); },
      text: label,
    });
    return el('div', { role: 'group', 'aria-label': 'Library or Coming up', class: 'inline-flex gap-4 items-center' }, [
      btn('library', 'Library'),
      btn('coming', 'Coming up'),
    ]);
  }

  // --- How it's shown ---

  /** The size and titles chosen, on the list as it is: nothing is read or
   *  drawn again. */
  drawLook() {
    for (const shown of [this.list, this.shelves.rows]) {
      shown.setAttribute('style', `--cover:${SIZES[this.state.size]}px`);
      shown.setAttribute('class', this.state.titles ? '' : 'no-titles');
    }
  }

  /** A choice of look, kept and shown at once. */
  look(change) {
    this.state = { ...this.state, ...change };
    this.keep();
    this.drawLook();
  }

  /** The covers' size: one slider for the screen's life, so a reload under
   *  it doesn't end a drag. A table's rows have none. */
  sizeSlider() {
    if (this.state.view === 'table') return null;
    if (!this.slider) {
      this.slider = el('input', {
        type: 'range', class: 'lib-size lib-extra', 'aria-label': 'Cover size', title: 'Cover size',
        min: '0', max: String(SIZES.length - 1), step: '1', value: String(this.state.size),
        oninput: (e) => this.look({ size: Number(e.target.value) }),
      });
    }
    return this.slider;
  }

  /** The fields shown beside a title in the list and the table. */
  details() {
    return this.offered((this.page && this.page.fields) || []).filter((f) => !this.state.hidden.includes(f.id));
  }

  /** What there is to choose in the view shown: `[label, on, choose]`. */
  viewOptions() {
    const s = this.state;
    if (s.view === 'covers') return [['Titles under covers', s.titles, (on) => this.look({ titles: on })]];
    if (s.mode === 'coming') return [];
    return this.offered((this.page && this.page.fields) || []).map((f) => [f.label, !s.hidden.includes(f.id), (on) => {
      const others = this.state.hidden.filter((id) => id !== f.id);
      this.set({ hidden: on ? others : [...others, f.id] });
    }]);
  }

  /** The button showing the view's options, none when it has none: one for
   *  the screen's life, as the Filters button. */
  viewButton() {
    if (!this.viewToggle) {
      this.viewToggle = el('button', {
        type: 'button', class: 'btn btn-xs lib-extra', 'aria-expanded': 'false', text: 'View',
        onclick: () => { this.viewOpen = !this.viewOpen; this.drawOptions(); },
      });
    }
    this.drawOptions();
    return this.viewToggles() ? this.viewToggle : null;
  }

  /** Whether there's anything to choose: a library's shelves always. */
  viewToggles() { return this.state.mode === 'library' || this.viewOptions().length > 0; }

  /** The options, drawn again only when what's offered changes, so the one
   *  just changed keeps its focus. */
  drawOptions() {
    const options = this.viewOptions();
    const open = !!this.viewOpen && this.viewToggles();
    this.viewToggle.setAttribute('aria-expanded', String(open));
    this.options.hidden = !open;
    const offered = JSON.stringify([this.state.mode, this.state.view, options.map(([label]) => label)]);
    if (offered === this.optionsDrawn) return;
    this.optionsDrawn = offered;
    this.options.replaceChildren(...options.map(([label, on, choose]) => el('label', { class: 'inline-flex gap-6 items-center' }, [
      el('input', { type: 'checkbox', ...(on ? { checked: true } : {}), onchange: (e) => choose(e.target.checked) }),
      label,
    ])), ...(this.state.mode === 'library' ? [this.shelves.choices] : []));
  }

  drawToolbar(page, comingTotal = 0) {
    const s = this.state;
    const select = (value, options, onchange, label) => el('select', { class: 'view-select lib-extra', 'aria-label': label, onchange: (e) => onchange(e.target.value) },
      options.map(([v, t]) => el('option', { value: v, text: t, ...(v === value ? { selected: '' } : {}) })));
    const search = this.searchBox(page && s.mode !== 'coming' ? (page.fields || []).filter((f) => f.filter !== false) : []);
    const input = this.search;
    // Moved into the new toolbar, the box loses its focus: given back.
    const typing = input.ownerDocument.activeElement === input && [input.selectionStart, input.selectionEnd];
    const mode = this.modeSwitch();
    // As the search box: moved into the new toolbar, given its focus back.
    const toggle = this.filtersToggle;
    const toggling = toggle && toggle.ownerDocument.activeElement === toggle;
    if (s.mode === 'coming') {
      this.toolbar.replaceChildren(el('div', { class: 'dt-toolbar flex-wrap gap-8 mb-12' }, [
        mode,
        search,
        this.filtersButton(),
        s.q ? el('a', { href: '#', class: 'link lib-wide', text: 'Clear', onclick: (e) => { e.preventDefault(); this.set({ q: '' }); } }) : null,
        this.clearButton(),
        el('span', { class: 'dt-spacer' }),
        el('span', { class: 'lib-count', text: `${comingTotal} shown` }),
        select(s.view, VIEWS, (v) => this.set({ view: v }), 'Show as'),
        this.sizeSlider(),
        this.viewButton(),
      ]));
    } else if (!page) {
      this.toolbar.replaceChildren(mode ? el('div', { class: 'dt-toolbar flex-wrap gap-8 mb-12' }, [mode]) : '');
    } else {
      const fields = this.offered(page.fields || []);
      const valueFilters = fields
        .filter((f) => (page.facets.fields || {})[f.id] || s.filters[f.id])
        .map((f) => {
          const values = Object.entries((page.facets.fields || {})[f.id] || {}).sort(([a], [b]) => a.localeCompare(b));
          const set = s.filters[f.id] || '';
          // The value set, as the library spells it; one it doesn't count is still said.
          const [chosen] = values.find(([v]) => v.toLowerCase() === set.toLowerCase()) || [set];
          const other = chosen && !values.some(([v]) => v === chosen) ? [[chosen, chosen]] : [];
          return select(chosen, [['', `Any ${f.label.toLowerCase()}`], ...values.map(([v, n]) => [v, `${v} (${n})`]), ...other],
            (v) => this.set({ filters: { ...s.filters, [f.id]: v } }), `Filter by ${f.label}`);
        });
      const root = !this.type;
      const have = this.haveWords();
      const sortable = [...(s.shelf ? [['', 'Latest first']] : []), ['title', 'Title'], ...fields.filter((f) => f.sort !== false).map((f) => [f.id, f.label]), ['available', have.label],
        ...(root ? [['media_type', 'Media type']] : [])];
      const groupable = [['', 'No grouping'], ...(root ? [['media_type', 'Media type'], ['plugin', 'Plugin']] : []),
        ...fields.filter((f) => f.group !== false).map((f) => [f.id, f.label]), ['available', have.label]];
      const { sort, dir } = this.order();
      const changed = s.q || s.have || s.shelf || Object.values(s.filters).some(Boolean);
      this.toolbar.replaceChildren(el('div', { class: 'dt-toolbar flex-wrap gap-8 mb-12' }, [
        mode,
        search,
        this.filtersButton(),
        this.pluginSelect(page, 'view-select lib-narrow lib-extra'),
        select(s.have, [['', have.any], ['yes', have.yes], ['no', have.no]], (v) => this.set({ have: v }), have.label),
        select(s.shelf, [['', 'Any shelf'], ...this.shelving.BUILT_IN], (v) => this.set({ shelf: v, ...LATEST }), 'Shelf'),
        ...valueFilters,
        changed ? el('a', { href: '#', class: 'link lib-wide', text: 'Clear', onclick: (e) => { e.preventDefault(); this.set({ q: '', have: '', filters: {}, shelf: '' }); } }) : null,
        this.clearButton(),
        this.shelving.filtered(s) ? el('button', { type: 'button', class: 'btn btn-xs lib-extra', text: 'Save as shelf', onclick: () => this.shelves.add(this.state) }) : null,
        el('span', { class: 'dt-spacer' }),
        el('span', { class: 'lib-count', text: `${page.total} shown` }),
        el('span', { class: 'lib-extra', text: 'Sort' }),
        select(sort, sortable, (v) => this.orderBy({ sort: v, dir }), 'Sort by'),
        sort ? el('button', { class: 'btn btn-xs lib-extra', type: 'button', title: 'Reverse', text: dir === 'asc' ? '↑' : '↓', onclick: () => this.orderBy({ sort, dir: dir === 'asc' ? 'desc' : 'asc' }) }) : null,
        select(s.group, groupable, (v) => this.set({ group: v }), 'Group by'),
        select(s.view, VIEWS, (v) => this.set({ view: v }), 'Show as'),
        this.sizeSlider(),
        this.viewButton(),
      ]));
    }
    if (toggling) toggle.focus();
    if (typing) {
      input.focus();
      input.setSelectionRange(...typing);
    }
  }

  // --- The search box ---

  /** The search box: the query's terms (`genre:horror`, of `fields`) as
   *  chips, each removable, and a box for words and the term being typed,
   *  its prefix and values suggested. One box for the screen's life, so a
   *  reload under it keeps its focus and what's being typed. */
  searchBox(fields) {
    if (!this.search) this.makeSearch();
    const input = this.search;
    const known = fields.map((f) => f.id).join(',');
    // Unless it's being typed in, the box shows the query as it's kept.
    if (input.ownerDocument.activeElement !== input || known !== this.searchKnown) {
      const { terms, words } = this.palantarr.queryTerms(this.state.q, fields);
      this.terms = terms;
      if (input.ownerDocument.activeElement !== input) input.value = words.join(' ');
    }
    this.searchFields = fields;
    this.searchKnown = known;
    this.drawTerms();
    return this.searchWrap;
  }

  makeSearch() {
    const input = el('input', { class: 'term-input', type: 'search', placeholder: 'Filter by title, or genre:…', 'aria-label': 'Filter by title or tag' });
    let timer = null;
    // The query as shown, kept and asked for: at once for a term, after a
    // pause for words. A term still being typed counts once it's finished.
    this.queryChanged = (now) => {
      clearTimeout(timer);
      const go = () => {
        const { word } = this.palantarr.typedTerms(input.value, this.searchFields);
        const typing = word && word.prefix !== null && this.searchFields.some((f) => f.id.toLowerCase() === word.prefix.toLowerCase());
        const q = [...this.terms.map(termText), (typing ? input.value.slice(0, word.start) : input.value).trim()].filter(Boolean).join(' ');
        if (q === this.state.q) return;
        this.state.q = q;
        this.keep();
        if (this.state.mode === 'coming') this.renderComing();
        else this.reload();
      };
      if (now) go();
      else timer = setTimeout(go, 300);
    };
    input.addEventListener('input', () => {
      const typed = this.palantarr.typedTerms(input.value, this.searchFields);
      if (typed.terms.length) {
        this.addTerms(typed.terms);
        input.value = typed.rest;
      }
      this.queryChanged(typed.terms.length > 0);
    });
    const box = this.palantarr.suggest(input, (_, asked) => this.suggestions(asked), (o) => this.picked(o));
    // After the suggestions' own keys: Enter with none chosen ends the term
    // being typed; Backspace in an empty box takes the last chip.
    input.addEventListener('keydown', (e) => {
      if (e.defaultPrevented) return;
      if (e.key === 'Enter') {
        const typed = this.palantarr.typedTerms(`${input.value} `, this.searchFields);
        if (!typed.terms.length) return;
        this.addTerms(typed.terms);
        input.value = typed.rest.trimEnd();
        this.queryChanged(true);
      } else if (e.key === 'Backspace' && !input.value && this.terms.length) {
        this.removeTerm(this.terms.length - 1);
      }
    });
    this.search = input;
    this.termChips = el('span', { class: 'term-chips' });
    this.searchWrap = el('div', { class: 'term-box' }, [this.termChips, box]);
  }

  /** A term's prefix in words: its field's label. */
  termLabel(t) {
    const f = (this.searchFields || []).find((x) => x.id === t.field);
    return `${f ? f.label : t.field}: ${t.value}`;
  }

  /** The chips, each with what plugins offer for its tag (tag.action:
   *  following it, say) beside it, but the user's own tags'. */
  drawTerms() {
    this.termChips.replaceChildren(...this.terms.map((t, n) => [
      el('span', { class: 'chip active term-chip' }, [
        el('span', { text: this.termLabel(t) }),
        el('button', { type: 'button', class: 'term-remove', 'aria-label': `Remove ${this.termLabel(t)}`, text: '×', onclick: () => this.removeTerm(n) }),
      ]),
      this.tagActions(t),
    ]).flat().filter(Boolean));
  }

  /** Term `t`'s tag actions (the shell's tag.action slot), kept while the
   *  term is, so a redraw doesn't start them again; none for the user's own
   *  tags, or in a frame, which has no slots. */
  tagActions(t) {
    if (t.field === OWN_TAG || typeof this.palantarr.slot !== 'function') return null;
    const key = `${t.field}:${t.value.toLowerCase()}`;
    this.placedActions = this.placedActions || new Map();
    for (const k of this.placedActions.keys()) {
      if (!this.terms.some((x) => `${x.field}:${x.value.toLowerCase()}` === k)) this.placedActions.delete(k);
    }
    if (!this.placedActions.has(key)) this.placedActions.set(key, this.palantarr.slot('tag.action', { prefix: t.field, value: t.value }));
    return this.placedActions.get(key);
  }

  /** `terms` added to the chips, each once (ignoring case). */
  addTerms(terms) {
    const same = (a, b) => a.field === b.field && a.value.toLowerCase() === b.value.toLowerCase();
    for (const t of terms) if (!this.terms.some((x) => same(x, t))) this.terms.push(t);
    this.drawTerms();
  }

  removeTerm(n) {
    if (n < 0) return;
    this.terms.splice(n, 1);
    this.drawTerms();
    this.search.focus();
    this.queryChanged(true);
  }

  /** What to offer for the word being typed: a prefix's field ids, or, after
   *  one, its values (the page's counts of them; `tag`'s, the user's own
   *  too). With nothing typed, the prefixes only when `asked` (ArrowDown). */
  suggestions(asked) {
    const fields = this.searchFields || [];
    const typed = this.palantarr.typedTerms(this.search.value, fields);
    const word = typed.word || { prefix: null, rest: '', start: typed.rest.length };
    const has = (s) => s.toLowerCase().includes(word.rest.toLowerCase());
    if (word.prefix === null) {
      if (!word.rest && !asked) return [];
      return fields.filter((f) => f.id.startsWith(word.rest.toLowerCase()) || f.label.toLowerCase().startsWith(word.rest.toLowerCase()))
        .slice(0, SUGGESTED).map((f) => ({ label: `${f.id}:`, hint: f.label, prefix: f.id, word }));
    }
    const f = fields.find((x) => x.id.toLowerCase() === word.prefix.toLowerCase());
    if (!f) return [];
    const counts = new Map(Object.entries(((this.page && this.page.facets.fields) || {})[f.id] || {}));
    if (f.id === OWN_TAG) for (const t of this.userTags) if (![...counts.keys()].some((k) => k.toLowerCase() === t.toLowerCase())) counts.set(t, null);
    const chosen = (v) => this.terms.some((t) => t.field === f.id && t.value.toLowerCase() === v.toLowerCase());
    return [...counts].filter(([v]) => has(v) && !chosen(v))
      .sort(([a, x], [b, y]) => (y ?? 0) - (x ?? 0) || a.localeCompare(b))
      .slice(0, SUGGESTED)
      .map(([v, n]) => ({ label: v, hint: n == null ? 'yours' : String(n), term: { field: f.id, value: v }, word }));
  }

  /** A suggestion picked: a prefix replaces the word being typed, and its
   *  values are offered; a value makes its term a chip. */
  picked(o) {
    const input = this.search;
    const before = input.value.slice(0, o.word.start);
    if (o.prefix) {
      input.value = `${before}${o.prefix}:`;
      input.focus();
      input.dispatchEvent(new Event('input'));
      return;
    }
    this.addTerms([o.term]);
    input.value = before;
    this.queryChanged(true);
  }

  /** What `available` reads as: had, or, in a device's copy of its
   *  server (the page's `available_here`), playable from this device. */
  haveWords() {
    return this.page && this.page.available_here
      ? { label: 'Available offline', any: 'Here or not', yes: 'Available offline', no: 'Not on this device', cell: 'Here' }
      : { label: 'Have it', any: 'Have it or not', yes: 'In library', no: 'Wanted', cell: 'Yes' };
  }

  groupLabel(key) {
    const by = this.state.group;
    if (by === 'media_type') return this.typeOf(key).name;
    if (by === 'plugin') return this.names[key] || key;
    if (by === 'available') return key === 'yes' ? this.haveWords().yes : this.haveWords().no;
    if (key === '') {
      const f = (this.page.fields || []).find((x) => x.id === by);
      return `No ${(f ? f.label : by).toLowerCase()}`;
    }
    return key;
  }

  /** A page's rows, after those shown: a new group starts a new block. */
  append(page) {
    if (!page.total) {
      const s = this.state;
      const filtered = this.shelving.filtered(s);
      const unanswered = (page.failures || []).length > 0;
      const unmatched = filtered && this.terms.length ? el('div', { class: 'mt-6' }) : null;
      this.list.replaceChildren(el('div', { class: 'empty-state' }, filtered
        ? [el('h3', { text: 'Nothing matches' }), unmatched, el('div', { text: unanswered ? 'Clear the filters to see everything, or wait for the plugins above.' : 'Clear the filters to see everything.' })]
        : unanswered
          ? [el('h3', { text: 'Nothing came' }), el('div', { text: "What answered has nothing here; the plugins above didn't answer." })]
          : [el('h3', { text: 'Nothing here yet' }), el('div', { text: 'The library is empty.' })]));
      this.more.replaceChildren();
      if (unmatched) this.unmatched(unmatched);
      return;
    }
    const grouped = !!this.state.group;
    let items = [];
    const flush = () => {
      if (!items.length) return;
      this.list.append(this.drawn(items));
      items = [];
    };
    for (const r of page.rows) {
      const key = grouped ? r.group : null;
      if (key !== this.lastGroup) {
        flush();
        if (grouped) this.list.append(el('div', { class: 'group-head', text: this.groupLabel(key) }));
        this.lastGroup = key;
      }
      items.push(r);
    }
    flush();
    const shown = page.offset + page.rows.length;
    this.more.replaceChildren(shown < page.total ? this.showMore(shown, page.total) : '');
  }

  /** Into `box`, which of the query's terms match nothing by themselves
   *  (in what's chosen besides), each with a button removing it; or, when
   *  each matches something, that they match nothing together. */
  async unmatched(box) {
    const asked = this.asked;
    const terms = [...this.terms];
    const base = this.query(0);
    for (const k of Object.keys(base)) if (k === 'have' || k === 'shelf' || k.startsWith('filter.')) delete base[k];
    box.replaceChildren(el('div', { class: 'muted', text: `Checking which of the ${terms.length === 1 ? 'term' : `${terms.length} terms`} match nothing…` }));
    let totals;
    try {
      totals = await Promise.all(terms.map((t) => this.palantarr.libraryPage({ ...base, q: termText(t), limit: 1 }).then((p) => p.total)));
    } catch (error) {
      if (asked === this.asked) box.replaceChildren(this.palantarr.failed("Couldn't check which terms match nothing", error, () => this.unmatched(box)));
      return;
    }
    if (asked !== this.asked) return;
    const none = terms.filter((_, n) => !totals[n]);
    const remove = (t) => el('button', {
      type: 'button', class: 'btn btn-xs', 'aria-label': `Remove ${this.termLabel(t)}`, text: 'Remove',
      onclick: () => this.removeTerm(this.terms.findIndex((x) => x.field === t.field && x.value === t.value)),
    });
    box.replaceChildren(...(none.length
      ? none.map((t) => el('div', { class: 'inline-flex gap-8 items-center' }, [el('span', { text: `${this.termLabel(t)} matches nothing.` }), remove(t)]))
      : [el('div', { text: 'Each term matches something, but not all of them together.' }),
        el('div', { class: 'inline-flex gap-8 items-center flex-wrap' }, terms.map((t) => el('span', { class: 'inline-flex gap-4 items-center' }, [el('span', { text: this.termLabel(t) }), remove(t)])))]));
  }

  /** The button adding the page from `shown`: for the query it was drawn
   *  for only, and a failure said beside it, keeping what's shown. */
  showMore(shown, total) {
    const asked = this.asked;
    const failed = el('div', { class: 'mt-6' });
    const more = async () => {
      button.disabled = true;
      failed.replaceChildren();
      const { page, error } = await this.fetch(shown);
      if (asked !== this.asked) return;
      if (page) {
        this.append(page);
        return;
      }
      button.disabled = false;
      failed.replaceChildren(this.palantarr.failed("Couldn't load more", error, more));
    };
    const button = el('button', { class: 'btn', type: 'button', text: `Show more (${shown} of ${total})`, onclick: more });
    return el('div', {}, [button, failed]);
  }

  /** `items` as the view chosen shows them. */
  drawn(items) {
    if (this.state.view === 'table') return this.table(items);
    const details = this.details();
    return this.pictured(items, {
      ...this.shown(),
      details: (i) => details.map((f) => [f.label, text(f, (i.fields || {})[f.id])]).filter(([, value]) => value),
    });
  }

  /** How an item is shown with its art: what opens it, and what's under it. */
  shown() {
    return {
      open: (i) => this.palantarr.showItem(i),
      under: (i) => [this.drawing.subtitle(i), i.available ? null : el('span', { class: 'tag', text: this.haveWords().no })],
    };
  }

  /** `items` with their art, `as` the view chosen (items.js): what's `under`
   *  each title, the `details` a list shows, and what `open`s one. */
  pictured(items, { open, under, details = () => [], as = this.state.view }) {
    const draw = as === 'list' ? this.drawing.rows : this.drawing.covers;
    return draw(el, items, {
      open, under, details, colour, picture: this.palantarr.picture,
      // In a device's copy of its server, what isn't here is greyed.
      elsewhere: (i) => !!(this.page && this.page.available_here && !i.available),
      typeIcon: (i, size) => this.typeIcon(i.media_type, size),
      // A media type's own page needn't say it on each.
      typed: !this.type,
    });
  }

  /** An item's or an entry's art in a table's row, else its type's icon. */
  thumb(i) {
    return this.palantarr.picture(i.image, { of: i.title, class: 'row-thumb', cover: true, instead: () => this.typeIcon(i.media_type) });
  }

  table(items) {
    const host = this.palantarr;
    const s = this.state;
    const have = this.haveWords();
    const fields = this.details();
    const cols = [
      { id: 'title', label: 'Title', cell: (i) => el('span', { class: 'inline-flex gap-8 items-center' }, [
        i.image ? this.thumb(i) : null, el('span', { text: i.title })]) },
      ...(this.type ? [] : [{ id: 'media_type', label: 'Type', cell: (i) => el('span', { class: 'inline-flex gap-6 items-center' }, [this.typeIcon(i.media_type), this.typeOf(i.media_type).name]) }]),
      ...fields.map((f) => ({ id: f.id, label: f.label, sortable: f.sort !== false, right: numeric(f), cell: (i) => text(f, (i.fields || {})[f.id]) })),
      { id: 'available', label: have.label, cell: (i) => el('span', { class: 'tag' + (i.available ? ' ok' : ''), text: i.available ? have.cell : have.no }) },
      { id: 'plugin', label: 'From', sortable: false, cell: (i) => el('span', { 'data-plugin': i.plugin, text: this.names[i.plugin] || i.plugin }) },
    ];
    return this.renderTable(items, cols, (i) => host.showItem(i), true);
  }

  /** `items` as a table of `cols`, each row `open`ed by its first cell, a
   *  button whose click covers the row (`.row-open`); a `sortable` column's
   *  label is a button sorting by it. */
  renderTable(items, cols, open, sortable) {
    const by = this.order();
    const sorts = (c) => sortable && c.sortable !== false;
    const th = (c) => el('th', {
      class: [sorts(c) ? 'dt-sortable' : null, c.right ? 'text-right' : null].filter(Boolean).join(' ') || null,
    }, sorts(c) ? [el('button', {
      type: 'button',
      onclick: () => this.orderBy({ sort: c.id, dir: by.sort === c.id && by.dir === 'asc' ? 'desc' : 'asc' }),
    }, [c.label, by.sort === c.id ? el('span', { class: 'dt-arrow', text: by.dir === 'asc' ? ' ▲' : ' ▼' }) : null])] : [c.label]);
    const cell = (i, c, n) => (n ? c.cell(i) : el('button', { type: 'button', class: 'row-open', onclick: () => open(i) }, [c.cell(i)]));
    // Fixed layout: every group's columns line up.
    return el('div', { class: 'table-wrap' }, el('table', { class: 'table-fixed' }, [
      el('thead', {}, el('tr', { class: 'dt-head' }, cols.map(th))),
      el('tbody', {}, items.map((i) => el('tr', {},
        cols.map((c, n) => el('td', { class: c.right ? 'text-right' : null }, [cell(i, c, n)]))))),
    ]));
  }

  /** Fetch this media type's coming-up entries from the merged calendar. */
  async reloadComing() {
    const host = this.palantarr;
    const t = this.mediaType;
    if (!t) return;
    const asked = (this.asked || 0) + 1;
    this.asked = asked;
    this.more.replaceChildren();
    this.drawToolbar(null, 0);
    this.list.replaceChildren(el('div', { class: 'muted', text: "Loading what's coming up…" }));
    const today = new Date();
    let cal;
    try {
      cal = await host.calendar(iso(today), iso(new Date(today.getTime() + AHEAD_DAYS * 86400000)), t.id);
    } catch (error) {
      if (asked !== this.asked) return;
      this.list.replaceChildren(host.failed("Couldn't load what's coming up", error, () => this.reloadComing()));
      return;
    }
    if (asked !== this.asked) return;
    this.comingEntries = (cal.entries || [])
      .filter((e) => String(e.at).slice(0, 10) >= iso(today))
      .sort((a, b) => String(a.at).localeCompare(String(b.at)));
    this.failed.coming = cal.failures || [];
    this.drawNotices();
    this.renderComing();
  }

  /** Draw the loaded coming-up entries in the view chosen. */
  renderComing() {
    const host = this.palantarr;
    const t = this.mediaType;
    const all = this.comingEntries || [];
    const needle = (this.state.q || '').trim().toLowerCase();
    const shown = needle
      ? all.filter((e) => `${e.title || ''} ${e.subtitle || ''} ${e.label || ''}`.toLowerCase().includes(needle))
      : all;
    this.drawToolbar(null, shown.length);
    this.more.replaceChildren();
    if (!shown.length) {
      const unanswered = (this.failed.coming || []).length > 0;
      this.list.replaceChildren(el('div', { class: 'empty-state' }, needle
        ? [el('h3', { text: 'Nothing matches' }), el('div', { text: 'Clear the filter to see everything.' })]
        : unanswered
          ? [el('h3', { text: 'Nothing came' }), el('div', { text: "What answered has nothing coming up; the plugins above didn't answer." })]
          : [el('h3', { text: `Nothing coming up for ${t.name}.` })]));
      return;
    }
    if (this.state.view === 'table') {
      const cols = [
        { id: 'title', label: 'Title', cell: (e) => el('span', { class: 'inline-flex gap-8 items-center' }, [
          e.image ? this.thumb(e) : null, el('span', { text: e.title })]) },
        { id: 'date', label: 'Date', cell: (e) => formatComingDate(e) },
        { id: 'label', label: 'Event', cell: (e) => (e.label ? el('span', { class: 'tag', text: e.label }) : '') },
        { id: 'plugin', label: 'From', cell: (e) => el('span', { 'data-plugin': e.plugin, text: this.names[e.plugin] || e.plugin }) },
      ];
      this.list.replaceChildren(this.renderTable(shown, cols, (e) => host.showEntry(e), false));
      return;
    }
    this.list.replaceChildren(this.pictured(shown, {
      open: (e) => host.showEntry(e),
      under: (e) => [formatComingDate(e), e.label ? el('span', { class: 'tag', text: e.label }) : null],
    }));
  }
}


customElements.define('palantarr-library', LibraryView);
