const css = `
  :host { display: block; }
  .bar { display: flex; flex-wrap: wrap; gap: 10px; align-items: center; margin-bottom: 14px; font-size: 12px; color: var(--fg-muted); }
  .bar button { font: inherit; padding: 4px 10px; border-radius: 6px; border: 1px solid var(--border); background: var(--bg-surface); color: var(--fg-primary); cursor: pointer; }
  .bar a { color: var(--accent-primary); text-decoration: none; margin-left: auto; }
  .row { display: grid; grid-template-columns: 1fr 110px 90px 80px; gap: 10px; align-items: center; padding: 8px 0; border-bottom: 1px solid var(--border); }
  .name { font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sub { font-size: 11px; color: var(--fg-muted); }
  .prog { height: 6px; background: var(--bg-elevated); border-radius: 999px; overflow: hidden; margin-top: 4px; }
  .prog > div { height: 100%; background: var(--accent-primary); }
  .act { font: inherit; font-size: 11px; padding: 3px 8px; border-radius: 5px; border: 1px solid var(--border); background: var(--bg-surface); color: var(--fg-primary); cursor: pointer; }
  .empty { color: var(--fg-muted); padding: 24px 0; }
`;

class Downloads extends HTMLElement {
  async connectedCallback() {
    this.host = this.palantarr;
    this.root = this.attachShadow({ mode: 'open' });
    // told: by refresh(), with a Retry.
    this.root.innerHTML = `<style>${css}</style><div class="bar"></div><div class="list"><div class="empty">Loading…</div></div>`;
    await this.refresh();
  }

  async refresh() {
    const bar = this.root.querySelector('.bar');
    const list = this.root.querySelector('.list');
    try {
      const data = await this.host.call('GET', 'torrents');
      bar.replaceChildren();
      const info = document.createElement('span');
      info.textContent = `↓ ${data.dl_speed} · ↑ ${data.up_speed} · ${data.connection || 'connected'}`;
      const btn = document.createElement('button');
      btn.textContent = 'Refresh';
      btn.onclick = () => this.refresh();
      bar.append(info, btn);
      if (data.public_url) {
        const a = document.createElement('a');
        a.href = data.public_url;
        a.target = '_blank';
        a.rel = 'noopener';
        a.textContent = 'Open qBittorrent';
        bar.append(a);
      }
      list.replaceChildren();
      const rows = data.torrents || [];
      if (!rows.length) {
        list.innerHTML = '<div class="empty">No transfers in qBittorrent.</div>';
        return;
      }
      for (const t of rows) {
        const paused = /paused|stopped/i.test(t.state || '');
        const pct = Math.round((t.progress || 0) * 100);
        const row = document.createElement('div');
        row.className = 'row';
        const left = document.createElement('div');
        const name = document.createElement('div');
        name.className = 'name';
        name.textContent = t.name;
        const sub = document.createElement('div');
        sub.className = 'sub';
        sub.textContent = `${t.state || 'unknown'}${t.category ? ` · ${t.category}` : ''}`;
        const prog = document.createElement('div');
        prog.className = 'prog';
        const fill = document.createElement('div');
        fill.style.width = `${pct}%`;
        prog.append(fill);
        left.append(name, sub, prog);

        const pctEl = document.createElement('div');
        pctEl.className = 'sub';
        pctEl.textContent = `${pct}%`;

        const spd = document.createElement('div');
        spd.className = 'sub';
        spd.textContent = t.dlspeed > 0 ? `↓ ${(t.dlspeed / 1048576).toFixed(1)} MiB/s` : t.upspeed > 0 ? `↑ ${(t.upspeed / 1048576).toFixed(1)} MiB/s` : '—';

        const act = document.createElement('button');
        act.className = 'act';
        act.textContent = paused ? 'Resume' : 'Pause';
        act.onclick = this.host.held(async () => {
          try {
            await this.host.call('POST', paused ? 'resume' : 'pause', { body: { hash: t.hash } });
            await this.refresh();
          } catch (e) {
            this.host.toast(`Action failed: ${e.message}`, true);
          }
        });
        row.append(left, pctEl, spd, act);
        list.append(row);
      }
    } catch (e) {
      list.replaceChildren(this.host.failed("Couldn't load downloads", e, () => this.refresh()));
    }
  }
}

customElements.define('palantarr-qbittorrent-downloads', Downloads);
