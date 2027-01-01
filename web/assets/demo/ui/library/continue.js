// Continue: Home's widget of what the user is partway through, the latest
// first (the library's In progress shelf), each opening where they were.

const SHOWN = 12;

const STYLE = `
.continue .home-list-head { align-items: center; justify-content: flex-start; }
.continue .covers { --cover: 104px; display: flex; overflow-x: auto; padding: 4px; }
.continue .cover { flex: 0 0 var(--cover); }
.continue .cover-sub { display: block; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.continue .cover:disabled { opacity: 0.6; }
`;

class Continue extends HTMLElement {
  async connectedCallback() {
    const host = this.palantarr;
    const { el } = host;
    const type = String((host.params && host.params.media_type) || '').trim();
    const seeAll = el('button', {
      type: 'button', class: 'btn btn-xs', 'aria-label': 'See all: In progress', text: 'See all',
      onclick: () => host.navigate(`#view?${new URLSearchParams({ plugin: 'library', id: 'library', ...(type ? { type } : {}), shelf: 'in_progress' })}`),
    });
    this.body = el('div', {}, el('div', { class: 'muted text-sm', text: "Loading what you're partway through…" }));
    this.replaceChildren(el('div', { class: 'continue' }, [
      el('div', { class: 'home-list-head' }, [el('h2', { text: 'Continue' }), seeAll]),
      this.body,
    ]));
    let drawing;
    let page;
    try {
      [drawing, page] = await Promise.all([
        host.module('items.js'),
        host.libraryPage({ shelf: 'in_progress', limit: SHOWN, ...(type ? { media_types: type } : {}) }),
      ]);
    } catch (error) {
      this.body.replaceChildren(host.failed("Couldn't load what you're partway through", error, () => this.connectedCallback()));
      return;
    }
    host.injectStyle('library-continue', drawing.STYLE + STYLE);
    // The blanks' icons: without them, the types' colours.
    const { values } = await host.readAll({ 'media types': [host.mediaTypes(), []] }, () => this.connectedCallback());
    const types = values['media types'];
    const covers = page.rows.length
      ? drawing.covers(el, page.rows, {
        open: (i, button) => this.open(i, button),
        under: (i) => [drawing.subtitle(i)],
        colour: host.typeColour,
        elsewhere: (i) => !!page.available_here && !i.available,
        picture: host.picture,
        typeIcon: (i, size) => drawing.typeIcon(el, host.typeColour, types.find((t) => t.id === i.media_type) || { id: i.media_type }, size),
        typed: !type,
      })
      : el('div', { class: 'muted text-sm', text: 'What you start and haven\'t finished shows here.' });
    this.body.replaceChildren(...[host.unanswered(page.failures || []), covers].filter(Boolean));
  }

  /** `item` where they were, its cover held while it opens. */
  async open(item, button) {
    button.disabled = true;
    try {
      await this.palantarr.openItem(item);
    } catch (error) {
      console.error("Couldn't open the item:", error);
      this.palantarr.toast(`Couldn't open "${item.title}": ${(error && error.message) || error}`, true);
    } finally {
      button.disabled = false;
    }
  }
}

customElements.define('palantarr-library-continue', Continue);
