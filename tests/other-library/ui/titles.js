// The other library's view: titles in a list, a page at a time. It takes
// what a link to a library may carry: `type`, `q`, `shelf` and
// `filter.<field>`.

const PAGE = 50;

class OtherLibrary extends HTMLElement {
  connectedCallback() {
    const { el } = this.palantarr;
    this.list = el('div');
    this.more = el('div');
    this.replaceChildren(this.list, this.more);
    return this.load(0);
  }

  query() {
    const { type, q, shelf, ...rest } = this.palantarr.params || {};
    const filters = Object.fromEntries(Object.entries(rest).filter(([k]) => k.startsWith('filter.')));
    return { ...(type ? { media_types: type } : {}), ...(q ? { q } : {}), ...(shelf ? { shelf } : {}), ...filters };
  }

  async load(offset) {
    const host = this.palantarr;
    const { el } = host;
    this.more.replaceChildren(el('div', { class: 'muted', text: offset ? `Loading titles from ${offset + 1}…` : 'Loading titles…' }));
    let page;
    try {
      page = await host.libraryPage({ ...this.query(), limit: PAGE, offset });
    } catch (error) {
      this.more.replaceChildren(host.failed("Couldn't load the titles", error, () => this.load(offset)));
      return;
    }
    this.list.append(...page.rows.map((i) => host.itemRow(i, { open: () => host.showItem(i) })));
    const shown = offset + page.rows.length;
    this.more.replaceChildren(...[
      host.unanswered(page.failures || []),
      el('div', { class: 'muted text-sm', text: page.total ? `${shown} of ${page.total} titles` : 'No titles' }),
      page.rows.length && shown < page.total
        ? el('button', { type: 'button', class: 'btn', text: 'Show more', onclick: () => this.load(shown) })
        : null,
    ].filter(Boolean));
  }
}

customElements.define('x-other-library', OtherLibrary);
