// UI components for the demo-games plugin:
// - `palantarr-demo-games-consoles`: games grouped by platform/console
// - `palantarr-demo-games-play-log`: interactive play log persisted in plugin storage

const baseCss = `
  :host { display: block; font: 13px/1.5 var(--font-sans, system-ui, sans-serif); color: var(--fg-primary); }
  .group { margin-bottom: 18px; }
  .group-title { font-size: 12px; font-weight: 600; text-transform: uppercase; letter-spacing: 0.04em;
                 color: var(--fg-muted); margin: 0 0 8px; display: flex; justify-content: space-between; }
  .cards { display: grid; grid-template-columns: repeat(auto-fill, minmax(240px, 1fr)); gap: 10px; }
  .card { background: var(--bg-surface); border: 1px solid var(--border); border-radius: 8px; padding: 10px 12px; }
  .card-title { font-weight: 600; margin-bottom: 3px; }
  .meta { font-size: 11px; color: var(--fg-muted); margin-bottom: 6px; }
  .overview { font-size: 12px; color: var(--fg-muted); margin: 0; }
  .tag { display: inline-block; font-size: 10px; padding: 1px 6px; border-radius: 999px;
         border: 1px solid var(--border); background: var(--bg-elevated); color: var(--fg-muted); margin-right: 4px; }
  .form { display: flex; flex-wrap: wrap; gap: 8px; margin-bottom: 14px; align-items: center; }
  .form .mins { width: 80px; }
  .form .note { flex: 1; }
  select, input, button { font: inherit; padding: 6px 8px; border-radius: 6px; border: 1px solid var(--border);
                          background: var(--bg-surface); color: var(--fg-primary); }
  button.primary { background: var(--accent-primary); color: #fff; border-color: var(--accent-primary); cursor: pointer; }
  .log-row { display: flex; gap: 10px; align-items: baseline; padding: 8px 0; border-bottom: 1px solid var(--border); }
  .log-game { font-weight: 600; }
  .log-meta { font-size: 11px; color: var(--fg-muted); }
  .log-note { flex: 1; font-size: 12px; color: var(--fg-muted); }
  .empty { color: var(--fg-muted); padding: 18px 0; }
`;

class DemoGamesConsoles extends HTMLElement {
  async connectedCallback() {
    const root = this.attachShadow({ mode: 'open' });
    root.innerHTML = `<style>${baseCss}</style><div class="body"></div>`;
    this.body = root.querySelector('.body');
    await this.load();
  }

  async load() {
    const host = this.palantarr;
    const body = this.body;
    body.innerHTML = '<div class="empty">Loading consoles…</div>';
    try {
      const data = await host.call('GET', 'consoles');
      const platforms = (data && Array.isArray(data.platforms)) ? data.platforms : [];
      body.replaceChildren();
      if (!platforms.length) {
        body.innerHTML = '<div class="empty">No games in the catalogue.</div>';
        return;
      }
      for (const p of platforms) {
        const sec = document.createElement('section');
        sec.className = 'group';
        const head = document.createElement('div');
        head.className = 'group-title';
        const nameSpan = document.createElement('span');
        nameSpan.textContent = p.platform;
        const countSpan = document.createElement('span');
        countSpan.textContent = `${p.games.length} game${p.games.length === 1 ? '' : 's'}`;
        head.append(nameSpan, countSpan);

        const cards = document.createElement('div');
        cards.className = 'cards';
        for (const g of p.games) {
          const card = document.createElement('div');
          card.className = 'card';
          const title = document.createElement('div');
          title.className = 'card-title';
          title.textContent = g.title;
          const meta = document.createElement('div');
          meta.className = 'meta';
          meta.textContent = `${g.year} · ${g.players}P · ${g.licence}`;
          const tags = document.createElement('div');
          const status = document.createElement('span');
          status.className = 'tag';
          status.textContent = g.owned ? 'In library' : 'Wanted';
          tags.appendChild(status);
          for (const genre of (g.genre || [])) {
            const t = document.createElement('span');
            t.className = 'tag';
            t.textContent = genre;
            tags.appendChild(t);
          }
          const ov = document.createElement('p');
          ov.className = 'overview';
          ov.textContent = g.overview || '';
          card.append(title, meta, tags, ov);
          cards.appendChild(card);
        }
        sec.append(head, cards);
        body.appendChild(sec);
      }
    } catch (e) {
      body.replaceChildren(host.failed('Could not load consoles', e, () => this.load()));
    }
  }
}

class DemoGamesPlayLog extends HTMLElement {
  async connectedCallback() {
    const host = this.palantarr;
    const root = this.attachShadow({ mode: 'open' });
    root.innerHTML = `<style>${baseCss}</style><div class="body"><div class="empty">Loading play log…</div></div>`;
    const body = root.querySelector('.body');

    const load = async () => {
      try {
        const [consoles, logData] = await Promise.all([
          host.call('GET', 'consoles'),
          host.call('GET', 'play-log'),
        ]);
        const games = ((consoles && consoles.platforms) || []).flatMap((p) => p.games || []);
        const entries = (logData && Array.isArray(logData.entries)) ? logData.entries : [];

        // No form: a framed screen's sandbox blocks submitting one.
        const form = document.createElement('div');
        form.className = 'form';
        const sel = document.createElement('select');
        for (const g of games) {
          const opt = document.createElement('option');
          opt.value = g.id;
          opt.textContent = `${g.title} (${g.platform})`;
          sel.appendChild(opt);
        }
        const mins = document.createElement('input');
        mins.type = 'number';
        mins.min = '1';
        mins.max = '1440';
        mins.value = '30';
        mins.className = 'mins';
        mins.placeholder = 'Mins';

        const note = document.createElement('input');
        note.type = 'text';
        note.placeholder = 'Session notes (optional)';
        note.className = 'note';

        const submit = document.createElement('button');
        submit.type = 'button';
        submit.className = 'primary';
        submit.textContent = 'Log session';

        form.append(sel, mins, note, submit);
        submit.onclick = host.held(async () => {
          try {
            await host.call('POST', 'play-log', {
              body: { game_id: sel.value, minutes: Number(mins.value) || 30, note: note.value.trim() },
            });
            host.toast('Play session logged');
            await load();
          } catch (err) {
            host.toast(`Could not save session: ${err.message || err}`, true);
          }
        });

        const list = document.createElement('div');
        if (!entries.length) {
          const empty = document.createElement('div');
          empty.className = 'empty';
          empty.textContent = 'No sessions logged yet. Pick a game above to log your first session.';
          list.appendChild(empty);
        } else {
          for (const e of entries) {
            const row = document.createElement('div');
            row.className = 'log-row';
            const g = document.createElement('span');
            g.className = 'log-game';
            g.textContent = e.title || e.game_id;
            const m = document.createElement('span');
            m.className = 'log-meta';
            m.textContent = `${e.minutes} min · ${(e.played_at || '').slice(0, 10)}`;
            const n = document.createElement('span');
            n.className = 'log-note';
            n.textContent = e.note || '';
            row.append(g, m, n);
            list.appendChild(row);
          }
        }
        body.replaceChildren(form, list);
      } catch (e) {
        body.replaceChildren(host.failed('Could not load play log', e, () => {
          body.innerHTML = '<div class="empty">Loading play log…</div>';
          load();
        }));
      }
    };
    await load();
  }
}

customElements.define('palantarr-demo-games-consoles', DemoGamesConsoles);
customElements.define('palantarr-demo-games-play-log', DemoGamesPlayLog);
