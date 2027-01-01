// The request view (`palantarr-request-search`): one search box, held to a
// media type someone takes requests for, and a Request on each result that
// may be asked for. The Requests frontend opens on it.

// The host API's element helper (palantarr.el), and what asking takes
// (asking.js), set as the screen connects.
let el;
let kit;

// Results come as they type: from this many characters, once they pause this long.
const SUGGEST_FROM = 2;
const SUGGEST_AFTER_MS = 300;

const STYLE = `
palantarr-request-search { display: block; }
palantarr-request-search .rq { min-height: 80vh; display: flex; flex-direction: column; justify-content: center;
  align-items: center; padding: 32px 16px; box-sizing: border-box; transition: padding .25s ease; }
palantarr-request-search .rq.searched { justify-content: flex-start; padding-top: 8vh; }
palantarr-request-search .rq-head { text-align: center; margin-bottom: 28px; }
palantarr-request-search .rq-head h1 { font-size: 30px; font-weight: 600; letter-spacing: -0.02em; margin: 0 0 10px; }
palantarr-request-search .rq-head p { margin: 0; font-size: 15px; }
palantarr-request-search .rq-panel, palantarr-request-search .rq-results { width: 100%; max-width: 760px;
  box-sizing: border-box; background: var(--bg-surface); border: 1px solid var(--border); border-radius: var(--radius-lg); }
palantarr-request-search .rq-panel { display: flex; gap: 10px; align-items: center; padding: 10px; }
palantarr-request-search .rq-panel select, palantarr-request-search .rq-panel input { font: inherit; font-size: 14px;
  color: var(--fg-primary); background: var(--bg-elevated); border: 1px solid var(--border); border-radius: var(--radius-md);
  padding: 9px 12px; }
palantarr-request-search .rq-panel select { flex: 0 0 auto; cursor: pointer; }
palantarr-request-search .rq-panel input { flex: 1 1 auto; min-width: 0; }
palantarr-request-search .rq-panel select:focus, palantarr-request-search .rq-panel input:focus {
  border-color: var(--accent-primary); }
palantarr-request-search .rq-panel .btn { padding: 9px 18px; }
palantarr-request-search .rq-results { margin-top: 16px; padding: 6px; }
palantarr-request-search .rq-results:empty { display: none; }
palantarr-request-search .rq-results > .muted, palantarr-request-search .rq-results > .notice { margin: 8px; }
palantarr-request-search .rq-row { position: relative; display: flex; flex-wrap: wrap; align-items: center; gap: 14px; padding: 10px; border-radius: var(--radius-md); }
palantarr-request-search .rq-row:hover, palantarr-request-search .rq-row:has(.row-open:focus-visible) { background: var(--hover); }
palantarr-request-search .rq-row:has(.row-open:focus-visible) { box-shadow: inset 0 0 0 1px var(--accent-primary); }
palantarr-request-search .rq-row .row-open:focus-visible { outline: none; }
palantarr-request-search .rq-cover { --w: 40px; --sit: 0.5; width: 40px; height: 60px; flex: 0 0 40px; object-fit: cover; border-radius: var(--radius-sm);
  background: var(--bg-elevated); display: flex; align-items: center; justify-content: center; }
palantarr-request-search .rq-cover img { width: 18px; height: 18px; opacity: .7; }
palantarr-request-search .rq-text { flex: 1 1 auto; min-width: 0; }
palantarr-request-search .rq-title { display: block; max-width: 100%; font-size: 14px; font-weight: 500; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
palantarr-request-search .rq-meta { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; min-height: 22px; margin-top: 4px; font-size: 12.5px; }
palantarr-request-search .rq-act { position: relative; z-index: 1; flex: 0 1 auto; display: flex; flex-wrap: wrap; gap: 6px; align-items: center; }
palantarr-request-search .rq-parts { position: relative; z-index: 1; flex: 1 0 100%; }
palantarr-request-search .rq-parts:empty { display: none; }
`;

class RequestSearch extends HTMLElement {
  async connectedCallback() {
    const host = this.palantarr;
    el = host.el;
    this.replaceChildren(el('style', { text: STYLE }), el('div', { class: 'muted', text: 'Loading…' }));
    try {
      kit = await host.module('asking.js');
      const [offered, all] = await Promise.all([host.call('GET', 'types'), host.mediaTypes()]);
      const ids = offered.media_types || [];
      this.types = all.filter((t) => ids.includes(t.id));
    } catch (e) {
      this.replaceChildren(el('style', { text: STYLE }), host.failed("Couldn't load what there is to request", e, () => this.connectedCallback()));
      return;
    }
    this.kept = host.storage ? host.storage('request.type') : null;
    const last = this.kept && this.kept.get();
    this.type = (this.types.find((t) => t.id === last) || this.types[0] || {}).id || null;
    this.draw();
    if (this.isConnected) this.unfollow = kit.follow(() => this.refresh(), () => kit.moving(this.asked || []));
  }

  disconnectedCallback() {
    if (this.unfollow) this.unfollow();
    this.unfollow = null;
    clearTimeout(this.typing);
  }

  /** Where each result shown stands now. */
  async refresh() {
    const { shown } = this;
    if (!shown || !shown.rows) return;
    kit.refreshed();
    try {
      const mine = (await kit.knownFor(this.palantarr).mine).requests || [];
      if (this.shown !== shown) return;
      shown.behind.replaceChildren();
      this.asked = mine;
      for (const row of shown.rows) row.stands();
    } catch (e) {
      shown.behind.replaceChildren(this.palantarr.failed("Couldn't refresh your requests", e, () => { kit.forget(); return this.refresh(); }));
    }
  }

  draw() {
    const page = el('div', { class: 'rq' });
    const head = el('div', { class: 'rq-head' }, [
      el('h1', { text: 'Request media' }),
      this.types.length ? el('p', { class: 'muted', text: kit.searchLine(this.types) }) : null,
    ]);
    if (!this.types.length) {
      page.append(head, el('div', { class: 'empty-state' }, [
        el('h3', { text: 'Nothing to request yet' }),
        el('div', { text: 'No plugin takes requests for any media type.' }),
      ]));
      this.replaceChildren(el('style', { text: STYLE }), page);
      return;
    }
    const select = el('select', {
      'aria-label': 'Media type',
      onchange: () => {
        this.type = select.value;
        if (this.kept) this.kept.set(this.type);
        if (input.value.trim()) this.search(input.value);
      },
    }, this.types.map((t) => el('option', { value: t.id, text: t.name || t.id, selected: t.id === this.type })));
    const input = el('input', {
      type: 'search',
      placeholder: 'Search by title…',
      'aria-label': 'Search',
      autocomplete: 'off',
      onkeydown: (e) => {
        if (e.key === 'Enter') { e.preventDefault(); clearTimeout(this.typing); this.search(input.value); return; }
        if (e.key !== 'ArrowDown') return;
        const first = this.results.querySelector('.rq-row .row-open');
        if (first) { e.preventDefault(); first.focus(); }
      },
      // Results as they type, once they pause.
      oninput: () => {
        clearTimeout(this.typing);
        if (input.value.trim().length < SUGGEST_FROM) return;
        this.typing = setTimeout(() => this.search(input.value), SUGGEST_AFTER_MS);
      },
    });
    // No form: a framed screen's sandbox blocks submitting one.
    const form = el('div', { class: 'rq-panel', role: 'search' }, [select, input,
      el('button', { type: 'button', class: 'btn btn-primary', text: 'Search', onclick: () => { clearTimeout(this.typing); this.search(input.value); } })]);
    this.page = page;
    this.results = el('div', { class: 'rq-results', 'aria-live': 'polite' });
    page.append(head, form, this.results);
    this.replaceChildren(el('style', { text: STYLE }), page);
    input.focus();
  }

  /** Searches the chosen type for `q`, and shows what may be asked for. */
  async search(q) {
    const query = String(q || '').trim();
    if (!query) return;
    const host = this.palantarr;
    const type = this.type;
    const shown = (this.shown = {});
    this.page.classList.add('searched');
    this.results.replaceChildren(el('div', { class: 'muted', text: 'Searching…' }));
    let res;
    let takers;
    let mine;
    let names;
    let unread;
    try {
      const k = kit.knownFor(host);
      // What the buttons need, said beside the results when it didn't load.
      const known = host.readAll(
        { 'what may be requested': [k.takers, {}], 'your requests': [k.mine, {}], "plugins' names": [host.pluginNames(), {}] },
        () => { kit.forget(); this.search(query); },
      );
      let read;
      [res, read] = await Promise.all([host.search(query, type), known]);
      ({ 'what may be requested': takers, 'your requests': mine, "plugins' names": names } = read.values);
      this.names = names;
      unread = read.notice;
    } catch (e) {
      if (this.shown === shown) this.results.replaceChildren(host.failed("Couldn't search", e, () => this.search(query)));
      return;
    }
    if (this.shown !== shown) return; // a later search is showing
    const results = (res.results || []).filter((r) => r.media_type === type);
    const failed = host.unanswered(res.failures || [], (id) => names[id] || id);
    const typeOf = this.types.find((t) => t.id === type) || {};
    this.asked = (mine && mine.requests) || [];
    shown.behind = el('div');
    shown.rows = results.map((r) => this.row(r, typeOf, takers));
    const rows = shown.rows.map((r) => r.node);
    this.results.replaceChildren(...[
      unread,
      shown.behind,
      failed,
      ...(rows.length ? rows : [el('div', { class: 'empty-state' }, [
        el('h3', { text: `No ${kit.inSentence(typeOf.name || type)} found` }),
        el('div', { text: `Nothing matches "${query}".` }),
      ])]),
    ].filter(Boolean));
  }

  /** Result `r` as a row: its cover, title, the plugin's line about it,
   *  where it stands, and Request, or its parts, when it may be asked for:
   *  its `node`, and `stands` to show where it stands now. */
  row(r, type, takers) {
    const host = this.palantarr;
    const item = {
      plugin: r.plugin, media_type: r.media_type, item_id: r.id, title: r.title,
      image: r.image || null, in_library: !!r.in_library, external_ids: r.external_ids, fields: r.fields || {},
    };
    const mine = () => kit.ofTitle(host, this.asked, item);
    const action = el('div', { class: 'rq-act' });
    const picker = el('div', { class: 'rq-parts' });
    const inParts = kit.takesParts(takers, item);
    let busy = false;
    const done = (made) => {
      busy = false;
      if (made) this.asked.push(made);
      picker.replaceChildren();
      stands();
    };
    const button = kit.takes(takers, item) && el('button', {
      type: 'button',
      class: 'btn btn-primary btn-xs',
      text: 'Request',
      onclick: async () => {
        busy = true;
        button.disabled = true;
        const made = await kit.ask(host, item);
        button.disabled = false;
        done(made);
      },
    });
    const choose = inParts && el('button', {
      type: 'button',
      class: 'btn btn-xs',
      text: 'Choose parts',
      onclick: () => {
        busy = true;
        picker.replaceChildren(kit.partsPicker(host, item, { mine: mine(), done, close: () => done(null) }));
      },
    });
    let last = null;
    const stands = () => {
      if (busy) return;
      const standing = kit.asked(mine(), null);
      const tags = standing ? [kit.tag(el, standing.status, standing.progress)]
        : inParts ? kit.partTags(el, mine(), null) : [];
      const now = JSON.stringify([!!standing, tags.map((t) => t.textContent)]);
      if (now === last) return;
      last = now;
      action.replaceChildren(...tags, ...(standing ? [] : [button, choose].filter(Boolean)));
    };
    stands();
    const sourceName = r.plugin ? ((this.names && this.names[r.plugin]) || r.plugin) : null;
    const node = el('div', { class: 'rq-row' }, [
      host.picture(r.image, {
        of: r.title, class: 'rq-cover', cover: true,
        instead: () => el('div', { class: 'rq-cover' }, type.icon ? el('img', { class: 'type-icon', src: type.icon, alt: '' }) : null),
      }),
      el('div', { class: 'rq-text' }, [
        el('button', { type: 'button', class: 'rq-title row-open', text: r.title, onclick: () => host.showItem(r) }),
        el('div', { class: 'rq-meta muted' }, [
          sourceName ? el('span', { class: 'tag', text: sourceName }) : null,
          r.subtitle ? el('span', { text: r.subtitle }) : null,
          r.in_library ? el('span', { class: 'tag ok', text: 'In library' }) : null,
        ]),
      ]),
      action,
      picker,
    ]);
    return { node, stands };
  }
}

customElements.define('palantarr-request-search', RequestSearch);
