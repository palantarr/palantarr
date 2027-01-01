// The search plugin's view: a query over every plugin that can search, and
// rows that open in the app's inspector. In-app, it uses the
// app's look; through the host API (`this.palantarr`) it searches,
// opens items, and places other plugins' row actions (host.slot).
//
// Its route: #view?plugin=search&id=search&q=<query>&type=<media type>.

const ROUTE = '#view?plugin=search&id=search';

// The host API's element helper (palantarr.el), set as a screen connects.
let el;

class SearchView extends HTMLElement {
  async connectedCallback() {
    el = this.palantarr.el;
    const host = this.palantarr;
    const params = host.params || {};
    const q = String(params.q || '').trim();
    const only = String(params.type || '');
    const { values, failed: unread, notice } = await host.readAll({
      'media types': [host.mediaTypes(), []],
      "plugins' names": [host.pluginNames(), {}],
    }, () => this.connectedCallback());
    const { 'media types': types, "plugins' names": names } = values;
    const searchable = types.filter((t) => (t.services || []).includes('search'));
    const typeOf = (id) => types.find((t) => t.id === id) || { id, name: id };
    const pluginName = (id) => names[id] || id;

    const input = el('input', { class: 'field-input flex-1', type: 'search', value: q, placeholder: 'A title, a name…', 'aria-label': 'Search for' });
    // A type no live plugin searches is still the one asked for: shown as
    // chosen, and nothing searched.
    const unknown = only && !searchable.some((t) => t.id === only);
    const typeSelect = el('select', { class: 'view-select', 'aria-label': 'Search in' }, [
      el('option', { value: '', text: 'Everything' }),
      ...searchable.map((t) => el('option', { value: t.id, text: t.name, ...(t.id === only ? { selected: '' } : {}) })),
      unknown ? el('option', { value: only, text: `${only} (not offered)`, selected: '' }) : null,
    ]);
    // No form: a framed screen's sandbox blocks submitting one.
    const go = () => {
      const p = new URLSearchParams();
      if (input.value.trim()) p.set('q', input.value.trim());
      if (typeSelect.value) p.set('type', typeSelect.value);
      host.navigate(ROUTE + (p.toString() ? '&' + p : ''));
    };
    input.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); go(); } });
    const form = el('div', { class: 'flex gap-8 mb-16', role: 'search' },
      [input, typeSelect, el('button', { class: 'btn btn-primary', type: 'button', text: 'Search', onclick: go })]);
    this.replaceChildren(...[notice, form].filter(Boolean));
    input.focus();

    // Unread, the types are unknown, not none.
    if (unread.includes('media types')) return;
    if (!searchable.length) {
      this.append(el('div', { class: 'empty-state' }, [el('h3', { text: 'Nothing can search' }), el('div', { text: 'No live plugin offers search.' })]));
      return;
    }
    if (!q) return;
    if (unknown) {
      this.append(el('div', { class: 'notice', text: `No live plugin searches “${only}”: choose Everything or another type.` }));
      return;
    }

    const status = el('div', { class: 'muted text-sm', text: 'Searching…' });
    this.append(status);
    let found;
    try {
      found = await host.search(q, only || undefined);
    } catch (e) {
      status.replaceWith(host.failed("Couldn't search", e, () => this.connectedCallback()));
      return;
    }
    status.remove();
    const failed = this.palantarr.unanswered(found.failures, pluginName);
    if (failed) this.append(failed);
    const results = found.results || [];
    if (!results.length) {
      this.append(el('div', { class: 'empty-state' }, [el('h3', { text: 'Nothing found' }), el('div', { text: `No plugin found “${q}”.` })]));
      return;
    }
    const rows = el('div', { class: 'rows' });
    for (const r of results) {
      const t = typeOf(r.media_type);
      const context = { plugin: r.plugin, media_type: r.media_type, item_id: r.id, title: r.title, image: r.image || undefined, in_library: !!r.in_library, external_ids: r.external_ids };
      rows.append(host.itemRow(r, {
        icon: t.icon,
        meta: `${t.name} · ${pluginName(r.plugin)}`,
        open: (item) => host.showItem(item),
        // Other plugins' actions on the row, e.g. Request.
        action: host.slot ? host.slot('item.row_action', context) : null,
      }));
    }
    this.append(el('div', { class: 'group-head' }, [el('span', { text: 'Found' }), el('span', { text: String(results.length) })]), rows);
  }
}

customElements.define('palantarr-search', SearchView);
