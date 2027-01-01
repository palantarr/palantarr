const css = `
  :host { display: block; }
  .add { display: flex; flex-wrap: wrap; gap: 8px; margin-bottom: 18px; }
  input, select { font: inherit; padding: 6px 10px; border: 1px solid var(--border); border-radius: 7px; background: var(--bg-surface); color: var(--fg-primary); }
  input { flex: 1 1 260px; }
  button { font: inherit; padding: 6px 12px; border: 1px solid var(--border); border-radius: 7px; background: var(--bg-surface); color: var(--fg-primary); cursor: pointer; }
  button.primary { background: var(--accent-primary); color: var(--accent-ink); border-color: var(--accent-primary); }
  h3 { font-size: 12px; text-transform: uppercase; letter-spacing: 0.05em; color: var(--fg-muted); margin: 16px 0 6px; }
  .row { display: flex; align-items: center; gap: 10px; padding: 7px 0; border-bottom: 1px solid var(--border); }
  .title { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 500; }
  .meta { font-size: 12px; color: var(--fg-muted); }
  .empty { color: var(--fg-muted); font-size: 13px; padding: 8px 0; }
`;

class MeTubeView extends HTMLElement {
  async connectedCallback() {
    this.host = this.palantarr;
    this.root = this.attachShadow({ mode: 'open' });
    this.root.innerHTML = `<style>${css}</style>
      <div class="add">
        <input type="url" name="url" placeholder="Paste a video or audio URL…" aria-label="Video or audio URL" />
        <select name="format" aria-label="Format">
          <option value="any">Video (best)</option>
          <option value="mp4">MP4</option>
          <option value="mp3">Audio (MP3)</option>
          <option value="m4a">Audio (M4A)</option>
        </select>
        <button type="button" class="primary">Download</button>
        <button type="button" class="refresh">Refresh</button>
      </div>
      <div class="body"><div class="empty">Loading…</div></div>`;
    // No form: a framed screen's sandbox blocks submitting one.
    const box = this.root.querySelector('[name="url"]');
    const add = this.host.held(async () => {
      const url = box.value.trim();
      const format = this.root.querySelector('[name="format"]').value;
      if (!url) return;
      try {
        await this.host.call('POST', 'add', { body: { url, format, quality: 'best' } });
        box.value = '';
        this.host.toast('Added to MeTube');
        await this.refresh();
      } catch (err) {
        this.host.toast(`Could not add: ${err.message}`, true);
      }
    });
    this.root.querySelector('.primary').onclick = add;
    box.onkeydown = (e) => { if (e.key === 'Enter') add(e); };
    this.root.querySelector('.refresh').onclick = () => this.refresh();
    await this.refresh();
  }

  async refresh() {
    const body = this.root.querySelector('.body');
    try {
      const data = await this.host.call('GET', 'history');
      body.replaceChildren();
      const renderSection = (label, map, where) => {
        const h = document.createElement('h3');
        h.textContent = label;
        body.append(h);
        const entries = Object.entries(map || {});
        if (!entries.length) {
          const empty = document.createElement('div');
          empty.className = 'empty';
          empty.textContent = where === 'queue' ? 'Nothing downloading.' : 'No completed downloads.';
          body.append(empty);
          return;
        }
        for (const [id, item] of entries) {
          const row = document.createElement('div');
          row.className = 'row';
          const title = document.createElement('div');
          title.className = 'title';
          title.textContent = item.title || item.url || id;
          const meta = document.createElement('span');
          meta.className = 'meta';
          meta.textContent = item.status || (typeof item.percent === 'number' ? `${Math.round(item.percent)}%` : '');
          const del = document.createElement('button');
          del.textContent = 'Remove';
          del.onclick = this.host.held(async () => {
            try {
              await this.host.call('POST', 'delete', { body: { id, where } });
              await this.refresh();
            } catch (err) {
              this.host.toast(`Could not remove: ${err.message}`, true);
            }
          });
          row.append(title, meta, del);
          body.append(row);
        }
      };
      renderSection('Active queue', data.queue, 'queue');
      renderSection('Completed', data.done, 'done');
    } catch (e) {
      body.replaceChildren(this.host.failed("Couldn't load MeTube", e, () => this.refresh()));
    }
  }
}

customElements.define('palantarr-metube', MeTubeView);
