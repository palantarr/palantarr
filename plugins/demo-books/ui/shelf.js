// The demo-books plugin's Book notes view: the books in the library, from every
// plugin (through the host API's merged library, its first page), each with
// a note of the user's own (kept by this plugin, through its backend).
// Everything goes through the host API, `this.palantarr`.

/** The most books shown: the largest page the server cuts. */
const SHELF = 500;

const css = `
  :host { display: block; }
  .row { display: flex; gap: 12px; align-items: center; padding: 8px 0; border-bottom: 1px solid var(--border); }
  .title { font-weight: 600; min-width: 0; flex: 0 1 260px; }
  .sub { color: var(--fg-muted); font-size: 12px; }
  input { flex: 1; font: inherit; padding: 5px 8px; border: 1px solid var(--border); border-radius: 6px;
          background: var(--bg-surface); color: var(--fg-primary); }
  input:focus { border-color: var(--accent-primary); }
  .empty { color: var(--fg-muted); padding: 24px 0; }
`;

class Shelf extends HTMLElement {
  async connectedCallback() {
    const root = this.attachShadow({ mode: 'open' });
    root.innerHTML = `<style>${css}</style><div class="list"></div>`;
    this.list = root.querySelector('.list');
    await this.load();
  }

  async load() {
    const host = this.palantarr;
    const list = this.list;
    list.innerHTML = '<div class="empty">Loading…</div>';
    try {
      const [page, mine] = await Promise.all([host.libraryPage({ media_types: 'book', limit: SHELF }), host.call('GET', 'notes')]);
      const notes = (mine && mine.notes) || {};
      list.replaceChildren();
      if (!page.rows.length) {
        list.innerHTML = '<div class="empty">No books in the library.</div>';
        return;
      }
      if (page.total > page.rows.length) {
        const more = document.createElement('div');
        more.className = 'empty';
        more.textContent = `The first ${page.rows.length} of ${page.total} books, by title.`;
        list.append(more);
      }
      for (const book of page.rows) {
        const key = `${book.plugin}:${book.id}`;
        const row = document.createElement('div');
        row.className = 'row';
        const title = document.createElement('div');
        title.className = 'title';
        title.textContent = book.title;
        const sub = document.createElement('div');
        sub.className = 'sub';
        sub.textContent = book.subtitle || '';
        title.append(document.createElement('br'), sub);
        const note = document.createElement('input');
        note.placeholder = 'A note for yourself';
        note.value = notes[key] || '';
        note.addEventListener('change', async () => {
          try {
            await host.call('POST', `notes/${key}`, { body: { text: note.value } });
            host.toast(`Note saved: ${book.title}`);
          } catch (e) {
            host.toast(`Not saved: ${e.message}`, true);
          }
        });
        row.append(title, note);
        list.append(row);
      }
    } catch (e) {
      list.replaceChildren(host.failed("Couldn't load the shelf", e, () => this.load()));
    }
  }
}

customElements.define('palantarr-demo-shelf', Shelf);
