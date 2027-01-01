// Shelves: the rows above a library, and the user's choice of them. In
// progress, Finished and Recently added are every library's; a user's own is
// the library's filters saved under a name (palantarr.shelves()). A row is
// the library's page with the shelf's filters, shown when it has something;
// "See all" sets them.

/** The shelves every library has: their id in a query, and name. */
export const BUILT_IN = [['in_progress', 'In progress'], ['finished', 'Finished'], ['added', 'Recently added']];
/** The most items a row shows. */
const IN_A_ROW = 24;

export const STYLE = `
.shelf { margin-bottom: 18px; }
.shelf-head { display: flex; align-items: center; gap: 12px; margin-bottom: 8px; }
.shelf-head h2 { margin: 0; font-size: 14px; font-weight: 600; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.shelf-head[hidden] { display: none; }
.shelf-head .btn { flex: none; }
.shelf .covers { display: flex; overflow-x: auto; scroll-padding: 4px; padding: 4px; margin: -4px; }
.shelf .cover { flex: 0 0 min(var(--cover), 104px); }
.shelf .cover-sub { display: block; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.shelf-choices { display: flex; flex-direction: column; gap: 6px; flex-basis: 100%; }
.shelf-choice { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
.shelf-choice label { flex: 0 1 auto; min-width: 0; overflow-wrap: anywhere; }
`;

/** What a library page is asked for by the filters `s` has, for `type` (none,
 *  every one). */
export function filtersAsked(type, s) {
  const q = {};
  if (type) q.media_types = type;
  else if (s.types.length) q.media_types = s.types.join(',');
  if (!type && s.plugin) q.plugins = s.plugin;
  if (s.q.trim()) q.q = s.q.trim();
  if (s.have) q.have = s.have;
  if (s.shelf) q.shelf = s.shelf;
  for (const [f, v] of Object.entries(s.filters)) if (v) q[`filter.${f}`] = v;
  return q;
}

const NONE = { q: '', have: '', filters: {}, types: [], plugin: '', shelf: '' };

/** Shelf `s`, one every library has (its id) or the user's own, as the
 *  library's filters. */
const filtersOf = (s) => (typeof s === 'string'
  ? { ...NONE, shelf: s }
  : { ...NONE, q: s.q || '', have: s.owned || '', filters: { ...(s.filters || {}) }, types: s.types || [], plugin: s.plugin || '', shelf: s.shelf || '' });

/** Whether any filter is set in `s`. */
export const filtered = (s) => !!(s.q.trim() || s.have || s.shelf || s.plugin || s.types.length || Object.values(s.filters).some(Boolean));

/** A name for the filters `s`: their values. */
const nameOf = (s) => [
  (BUILT_IN.find(([id]) => id === s.shelf) || [])[1], ...Object.values(s.filters), s.q.trim(),
].filter(Boolean).join(' · ');

const newId = () => `shelf-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`;

/** The shelves of `view`, a library: `rows` and `choices`, elements to
 *  place. `view` says its `type`, `state` and `cover(item)`; is told what
 *  failed (`shelvesFailed(failures)`); and `choose`s filters, and `hide`s
 *  a shelf or not. */
export class Shelves {
  constructor(host, view) {
    this.host = host;
    this.view = view;
    this.own = [];
    this.rows = host.el('div', { class: 'lib-shelves' });
    this.notice = host.el('div');
    this.choices = host.el('div', { class: 'shelf-choices', role: 'group', 'aria-label': 'Shelves above the library' });
    this.shown = false;
  }

  /** The user's own, read: again by Retry. The rows wait for them. */
  load() {
    this.ready = this.read();
    return this.ready;
  }

  async read() {
    try {
      this.own = await this.host.shelves();
      this.notice.replaceChildren();
    } catch (error) {
      this.notice.replaceChildren(this.host.failed("Couldn't load your shelves", error, () => this.load().then(() => this.refresh())));
    }
    this.drawChoices();
  }

  /** The filters of the shelf `id` names, one of theirs or every
   *  library's; null, there's none. */
  filters(id) {
    if (BUILT_IN.some(([known]) => known === id)) return filtersOf(id);
    const own = this.own.find((s) => s.id === id);
    return own ? filtersOf(own) : null;
  }

  all() { return [...BUILT_IN.map(([id, label]) => ({ id, label })), ...this.own]; }

  // --- The rows ---

  /** The rows shown, or not: read as they come to be shown. */
  show(on) {
    if (on === this.shown) return;
    this.shown = on;
    this.refresh();
  }

  /** Each shelf chosen, read anew: its row in its place once it answers
   *  with something. */
  async refresh() {
    const asked = (this.asked || 0) + 1;
    this.asked = asked;
    await this.ready;
    if (asked !== this.asked) return;
    const chosen = this.shown ? this.all().filter((s) => !this.view.state.hiddenShelves.includes(s.id)) : [];
    this.failures = new Map();
    this.view.shelvesFailed([]);
    let waiting = chosen.length;
    const loading = this.host.el('div', { class: 'muted text-sm mb-10', text: 'Loading your shelves…' });
    const places = chosen.map((s) => [s, this.host.el('div')]);
    // Over the library itself, once there's a row above it.
    this.rest = this.host.el('div', { class: 'shelf-head', hidden: true }, [this.host.el('h2', { text: 'Everything' })]);
    this.rows.replaceChildren(this.notice, waiting ? loading : '', ...places.map(([, at]) => at), this.rest);
    for (const [s, at] of places) {
      this.fill(s, at, asked).then(() => {
        waiting -= 1;
        if (!waiting) loading.replaceWith();
      });
    }
  }

  async fill(s, at, asked) {
    try {
      const page = await this.host.libraryPage({ ...filtersAsked(this.view.type, this.filters(s.id)), limit: IN_A_ROW });
      if (asked !== this.asked) return;
      this.failures.set(s.id, page.failures || []);
      this.view.shelvesFailed([...this.failures.values()].flat());
      at.replaceChildren(page.total ? this.row(s, page) : '');
      if (page.total) this.rest.hidden = false;
    } catch (error) {
      if (asked === this.asked) at.replaceChildren(this.host.failed(`Couldn't load ${s.label}`, error, () => this.fill(s, at, asked)));
    }
  }

  row(s, page) {
    const { el } = this.host;
    return el('section', { class: 'shelf', 'aria-label': s.label }, [
      el('div', { class: 'shelf-head' }, [
        el('h2', { text: s.label }),
        el('button', {
          type: 'button', class: 'btn btn-xs', 'aria-label': `See all: ${s.label}`, text: `See all (${page.total})`,
          onclick: () => this.view.choose(this.filters(s.id)),
        }),
      ]),
      this.view.covers(page.rows),
    ]);
  }

  // --- The user's choice of them ---

  /** Each shelf, shown above the library or not; and one of their own
   *  renamed, moved or removed. The control used keeps its focus. */
  drawChoices() {
    const { el } = this.host;
    const { activeElement } = this.choices.ownerDocument;
    const used = activeElement && activeElement.dataset ? activeElement.dataset.shelfDo : null;
    const button = (s, act, text, label, onclick, disabled = false) => el('button', {
      type: 'button', class: 'btn btn-xs', 'data-shelf-do': `${act}:${s.id}`, 'aria-label': `${label} ${s.label}`, text, onclick, ...(disabled ? { disabled: true } : {}),
    });
    const hidden = this.view.state.hiddenShelves;
    this.choices.replaceChildren(el('div', { class: 'muted text-sm', text: 'Shelves above the library' }), ...this.all().map((s) => {
      const n = this.own.indexOf(s);
      return el('div', { class: 'shelf-choice' }, [
        el('label', { class: 'inline-flex gap-6 items-center' }, [
          el('input', { type: 'checkbox', 'data-shelf-do': `show:${s.id}`, ...(hidden.includes(s.id) ? {} : { checked: true }), onchange: (e) => this.view.hide(s.id, !e.target.checked) }),
          s.label,
        ]),
        ...(n < 0 ? [] : [
          button(s, 'rename', 'Rename', 'Rename', () => this.rename(s)),
          button(s, 'up', '↑', 'Move up', () => this.move(s, -1), n === 0),
          button(s, 'down', '↓', 'Move down', () => this.move(s, 1), n === this.own.length - 1),
          button(s, 'remove', 'Remove', 'Remove', () => this.remove(s)),
        ]),
      ]);
    }));
    if (used) this.refocus(used);
  }

  /** The control `used`, drawn again, focused; one gone or now disabled,
   *  another of the shelf's, else the first. */
  refocus(used) {
    const controls = this.choices.querySelectorAll('[data-shelf-do]');
    const id = used.slice(used.indexOf(':') + 1);
    const can = [...controls].filter((c) => !c.disabled);
    const next = can.find((c) => c.dataset.shelfDo === used) || can.find((c) => c.dataset.shelfDo.endsWith(`:${id}`)) || can[0];
    if (next) next.focus();
  }

  /** Their own as `change` makes them of what's kept now, saved and shown:
   *  whether they were. */
  async save(change) {
    try {
      const next = change(await this.host.shelves());
      await this.host.saveShelves(next);
      this.own = next;
    } catch (error) {
      console.error("Couldn't save your shelves:", error);
      this.host.toast(`Couldn't save your shelves: ${(error && error.message) || error}`, true);
      return false;
    }
    this.drawChoices();
    this.refresh();
    return true;
  }

  /** The filters `state` has, saved under the name they give. */
  async add(state) {
    const answer = await this.host.prompt('Save what these filters show as a shelf, named:', nameOf(state));
    const label = String(answer || '').trim();
    if (!label) return;
    const { q, have: owned, filters, types, plugin, shelf } = state;
    const made = { id: newId(), label, q: q.trim(), owned, filters: { ...filters }, ...(this.view.type ? {} : { types, plugin }), shelf };
    if (await this.save((own) => [...own, made])) this.host.toast(`Saved the shelf "${label}"`);
  }

  async rename(s) {
    const answer = await this.host.prompt(`Rename the shelf "${s.label}" to:`, s.label);
    const label = String(answer || '').trim();
    if (label && label !== s.label) await this.save((own) => own.map((x) => (x.id === s.id ? { ...x, label } : x)));
  }

  /** `s` moved `by` places among their own. */
  move(s, by) {
    return this.save((own) => {
      const from = own.findIndex((x) => x.id === s.id);
      const rest = own.filter((x) => x.id !== s.id);
      if (from >= 0) rest.splice(Math.max(0, from + by), 0, own[from]);
      return rest;
    });
  }

  async remove(s) {
    if (await this.host.confirm(`Remove the shelf "${s.label}"? What's on it stays in the library.`)) await this.save((own) => own.filter((x) => x.id !== s.id));
  }
}
