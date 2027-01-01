// The Inbox (`palantarr-inbox`): the files of no known type waiting for a
// person, each with every identifier's candidates, best first, and what
// each signal said. Picking one imports the file through the plugin that
// named it; when none is right, a catalogue of a type something imports is
// searched, and its title picked. Everything goes through the host API,
// `this.palantarr`.

// The host API's element helper (palantarr.el), set as the screen connects.
let el;

class InboxView extends HTMLElement {
  connectedCallback() {
    el = this.palantarr.el;
    this.draw();
  }

  async draw() {
    const host = this.palantarr;
    this.types = null;
    this.replaceChildren(el('div', { class: 'muted', text: 'Loading the inbox…' }));
    let files;
    try {
      files = (await host.call('GET', 'files')).files || [];
    } catch (e) {
      this.replaceChildren(host.failed("Couldn't load the inbox", e, () => this.draw()));
      return;
    }
    const scan = el('button', { class: 'btn btn-sm', type: 'button', text: 'Scan now', onclick: () => this.scan(scan) });
    const head = el('div', { class: 'flex gap-12 items-center justify-between mb-12' }, [
      el('div', { class: 'muted', text: files.length ? `${files.length} file(s) waiting for you` : 'Nothing is waiting: files put in the inbox folder show here once identified.' }),
      scan,
    ]);
    this.replaceChildren(head, ...files.map((f) => this.row(f)));
  }

  async scan(button) {
    button.disabled = true;
    try {
      const done = await this.palantarr.call('POST', 'scan', { body: {} });
      this.palantarr.toast(`${done.identified} identified, ${done.imported} imported`);
    } catch (e) {
      this.palantarr.toast(`Not scanned: ${e.message}`, true);
    }
    this.draw();
  }

  row(f) {
    const host = this.palantarr;
    const name = `pick-${f.id}`;
    const picks = (f.candidates || []).map((c, n) => el('label', { class: 'candidate block py-4' }, [
      el('input', { type: 'radio', name, value: String(n), checked: n === 0 }),
      ' ',
      el('strong', { text: `${c.title}${c.year ? ` (${c.year})` : ''}` }),
      el('span', { class: 'muted', text: ` · ${c.media_type} · ${c.confidence} · ${c.plugin}${(c.parts || []).length ? ` · ${c.parts.join(', ')}` : ''}` }),
      (c.evidence || []).length ? el('details', { class: 'ml-22' }, [
        el('summary', { class: 'muted', text: 'Why' }),
        el('ul', { class: 'my-4' }, c.evidence.map((e) => el('li', {
          text: `${e.agrees ? '+' : '−'} ${e.signal}${e.detail ? `: ${e.detail}` : ''}`,
        }))),
      ]) : null,
    ]));
    const chosen = () => {
      const on = this.querySelector(`input[name="${name}"]:checked`);
      return on ? Number(on.value) : 0;
    };
    const act = async (path, body, said) => {
      try {
        const after = await host.call('POST', `files/${f.id}/${path}`, { body });
        host.toast(said(after), after.state === 'waiting');
      } catch (e) {
        host.toast(e.message, true);
      }
      await this.draw();
    };
    const search = el('details', { class: 'mt-6' }, [
      el('summary', { class: 'muted', text: 'Search a catalogue' }),
    ]);
    search.addEventListener('toggle', () => {
      if (search.open && search.children.length === 1) search.append(this.searcher(f, act));
    });
    const actions = el('div', { class: 'flex gap-8 mt-6' }, [
      picks.length ? el('button', {
        class: 'btn btn-sm btn-primary', type: 'button', text: 'Import',
        onclick: () => act('import', { candidate: chosen() }, (after) => after.outcome || 'Imported'),
      }) : null,
      el('button', {
        class: 'btn btn-sm', type: 'button', text: 'Ignore',
        onclick: () => act('ignore', {}, () => `Left alone: ${f.name}`),
      }),
    ]);
    return el('div', { class: 'card p-12 mb-10' }, [
      el('div', { class: 'flex gap-8 items-baseline flex-wrap' }, [
        el('strong', { text: f.name, class: 'break-all' }),
        el('span', { class: 'muted', text: host.bytes(f.size_bytes) }),
      ]),
      el('div', { class: 'muted', text: f.asks ? `For you to say: ${f.asks}` : 'Settled' }),
      f.outcome ? el('div', { class: 'notice', text: f.outcome }) : null,
      (f.unanswered || []).length ? el('div', { class: 'muted', text: `Didn't answer: ${f.unanswered.join('; ')}` }) : null,
      ...picks,
      search,
      actions,
    ]);
  }

  // The types something imports, asked once a draw.
  importable() {
    if (!this.types) this.types = this.palantarr.call('GET', 'types').then((r) => r.types || []);
    return this.types;
  }

  // A catalogue search for `f`: a type something imports, words (its best
  // candidate's title, or its name), and the titles found, each picked
  // through `act` at the parts said.
  searcher(f, act) {
    const host = this.palantarr;
    const best = (f.candidates || [])[0];
    const stem = f.name.split('/').pop().replace(/\.[^.]+$/, '').replace(/[._]+/g, ' ').trim();
    const type = el('select', { class: 'view-select', 'aria-label': 'Media type' });
    const query = el('input', { class: 'field-input', type: 'search', value: best ? best.title : stem, 'aria-label': 'Search for' });
    const said = (f.candidates || []).flatMap((c) => c.parts || []);
    const parts = el('input', {
      class: 'field-input', type: 'text', 'aria-label': 'Parts',
      placeholder: said.length ? `Parts, as candidates say them: ${said.join(', ')}` : 'Parts, if not the whole title',
    });
    const found = el('div', { class: 'mt-6' });
    const go = el('button', { class: 'btn btn-sm', type: 'button', text: 'Search' });
    const run = async () => {
      if (!type.value || !query.value.trim()) return;
      go.disabled = true;
      found.replaceChildren(el('div', { class: 'muted', text: 'Searching…' }));
      try {
        const r = await host.call('POST', 'search', { body: { media_type: type.value, query: query.value.trim() } });
        found.replaceChildren(...this.found(r, (t) => act('import', {
          pick: {
            media_type: type.value, title: t.title, year: t.year, external_ids: t.external_ids || {},
            parts: parts.value.split(',').map((p) => p.trim()).filter(Boolean),
          },
        }, (after) => after.outcome || 'Imported')));
      } catch (e) {
        found.replaceChildren(host.failed("Couldn't search", e, run));
      }
      go.disabled = false;
    };
    go.onclick = run;
    query.addEventListener('keydown', (e) => { if (e.key === 'Enter') run(); });
    const form = el('div', { class: 'flex gap-8 flex-wrap items-center mt-6' }, [type, query, parts, go]);
    const box = el('div', { class: 'ml-22' }, [form, found]);
    const fill = () => this.importable().then((types) => {
      if (!types.length) {
        box.replaceChildren(el('div', { class: 'muted', text: 'Nothing here imports a media type: install a library manager to search for one.' }));
        return;
      }
      type.replaceChildren(...types.map((t) => el('option', { value: t.id, text: t.name || t.id })));
      if (best && types.some((t) => t.id === best.media_type)) type.value = best.media_type;
    }).catch((e) => {
      // Asked again on a retry, not answered from the failed read.
      this.types = null;
      box.replaceChildren(host.failed("Couldn't list the media types", e, () => {
        box.replaceChildren(form, found);
        fill();
      }));
    });
    fill();
    return box;
  }

  // A search's titles, each with a button picking it; or why there are none.
  found(r, pick) {
    const items = r.items || [];
    const unanswered = (r.unanswered || []).length ? [el('div', { class: 'muted', text: `Didn't answer: ${r.unanswered.join('; ')}` })] : [];
    if (!items.length) return [el('div', { class: 'muted', text: r.reason || 'Nothing found: try other words.' }), ...unanswered];
    return [...items.map((t) => el('div', { class: 'flex gap-10 items-start py-6' }, [
      this.palantarr.picture(t.image, { of: t.title, class: 'row-thumb', cover: true }),
      el('div', { class: 'flex-1 min-w-0' }, [
        el('strong', { text: `${t.title}${t.year ? ` (${t.year})` : ''}` }),
        el('span', { class: 'muted', text: ` · ${t.plugin}` }),
        t.overview ? el('div', { class: 'muted', text: t.overview }) : null,
      ]),
      el('button', { class: 'btn btn-sm btn-primary', type: 'button', text: 'Import as this', onclick: () => pick(t) }),
    ])), ...unanswered];
  }
}

customElements.define('palantarr-inbox', InboxView);
