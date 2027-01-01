// Unified Activity view (`palantarr-activity`): live download queue across
// all plugins offering the `queue` capability, read again on news of a
// download or media, and every few seconds while one is unfinished.

// The host API's element helper and byte size (palantarr.el, .bytes), set
// as a screen connects.
let el;
let bytes;

const STYLE = `
palantarr-activity .ac-bar { height: 6px; background: var(--bg-elevated); border-radius: 999px; overflow: hidden; min-width: 90px; max-width: 160px; flex: 0 0 120px; }
palantarr-activity .ac-fill { height: 100%; background: var(--accent-primary); transition: width .2s ease; }
palantarr-activity .ac-note { color: var(--warn); }
palantarr-activity .ac-pct { font-size: 11.5px; min-width: 38px; text-align: right; }
`;

function fmtEta(secs) {
  if (typeof secs !== 'number' || !Number.isFinite(secs) || secs <= 0) return '';
  if (secs < 60) return `${Math.round(secs)}s`;
  const m = Math.floor(secs / 60);
  if (m < 60) return `${m}m`;
  const h = Math.floor(m / 60);
  return `${h}h ${m % 60}m`;
}

function statusTone(s) {
  if (s === 'completed') return 'ok';
  if (s === 'failed') return 'err';
  if (s === 'stalled' || s === 'paused') return 'warn';
  return '';
}

// Each status, in the order the rows are, and what the count calls it.
const COUNTED = [
  ['failed', 'failed'], ['stalled', 'stalled'], ['downloading', 'downloading'], ['importing', 'importing'],
  ['paused', 'paused'], ['queued', 'waiting'], ['completed', 'finished'],
];

/** How many of `items` there are of each status; '' for none. */
function counted(items) {
  const of = (status) => items.filter((it) => it.status === status).length;
  const others = items.filter((it) => !COUNTED.some(([status]) => status === it.status)).length;
  return [...COUNTED.map(([status, said]) => [of(status), said]), [others, 'other']]
    .filter(([n]) => n).map(([n, said]) => `${n} ${said}`).join(', ');
}

const FINISHED = ['completed', 'failed'];
const READ_AGAIN_MS = 3000;

class ActivityView extends HTMLElement {
  connectedCallback() {
    el = this.palantarr.el;
    bytes = this.palantarr.bytes;
    this._onEvent = (ev) => {
      const kind = ev && ev.detail && ev.detail.kind;
      if (typeof kind === 'string' && (kind.startsWith('download.') || kind.startsWith('media.'))) {
        this.draw(true);
      }
    };
    window.addEventListener('palantarr:event', this._onEvent);
    this.draw(false);
  }

  disconnectedCallback() {
    clearTimeout(this._again);
    this._again = null;
    if (this._onEvent) {
      window.removeEventListener('palantarr:event', this._onEvent);
      this._onEvent = null;
    }
  }

  /** The queue as it is now; `silent`, in place of what's shown. */
  async draw(silent) {
    const host = this.palantarr;
    const drawing = (this._drawing || 0) + 1;
    this._drawing = drawing;
    clearTimeout(this._again);
    if (!silent) {
      this._list = null;
      this.replaceChildren(el('div', { class: 'muted', text: 'Loading activity queue…' }));
    }
    try {
      this._names ||= this.names();
      const [data, names] = await Promise.all([host.call('GET', 'queue'), this._names]);
      if (this._drawing !== drawing) return;
      this.show(data, names);
    } catch (e) {
      if (this._drawing !== drawing) return;
      const failed = host.failed("Couldn't load the queue", e, () => this.draw(!!this._list));
      if (this._list) this._notice.replaceChildren(failed);
      else this.replaceChildren(failed);
    }
    if (this._unfinished) this.readAgain();
  }

  /** Reads the queue again shortly, once the page is seen. */
  readAgain() {
    if (!this._onEvent) return;
    this._again = setTimeout(() => { if (document.hidden) this.readAgain(); else this.draw(true); }, READ_AGAIN_MS);
  }

  /** The plugins' and media types' names, by id; none (ids stand in) for
   *  those that can't be read. */
  async names() {
    const host = this.palantarr;
    const types = async () => Object.fromEntries((await host.mediaTypes()).map((t) => [t.id, t.name]));
    const [plugins, kinds] = await Promise.allSettled([host.pluginNames(), types()]);
    for (const read of [plugins, kinds]) {
      if (read.status === 'rejected') console.error("Couldn't read the names shown in the queue:", read.reason);
    }
    return { plugins: plugins.value || {}, types: kinds.value || {} };
  }

  /** Shows `data`, by `names`, the rows there already changed in place. */
  show(data, names) {
    const plugin = (id) => names.plugins[id] || id;
    const items = data.items || [];
    const failures = data.failures || [];
    this._unfinished = items.some((it) => !FINISHED.includes(it.status));
    if (!this._list) {
      this._rows = new Map();
      this._count = el('div', { class: 'muted text-sm' });
      this._notice = el('div');
      this._list = el('div');
      this.replaceChildren(el('style', { text: STYLE }), el('div', {}, [
        el('div', { class: 'flex items-center justify-between gap-8 mb-10' }, [
          this._count,
          el('button', { class: 'btn btn-xs', type: 'button', text: 'Refresh', onclick: () => this.draw(false) }),
        ]),
        this._notice,
        this._list,
      ]));
    }
    this._count.textContent = counted(items);
    this._notice.replaceChildren(...(failures.length ? [this.palantarr.unanswered(failures, plugin)] : []));
    // Said only of one that can be: a manager's own row, or another tool's, can't.
    const removable = (it) => !!data.can_remove && it.removable === true;
    const keyOf = (it) => JSON.stringify([it.plugin, it.id, removable(it)]);
    const keys = items.map(keyOf);
    const had = [...this._rows.keys()];
    const rows = new Map(items.map((it, i) => [keys[i], this._rows.get(keys[i]) || this.row(it, removable(it), names)]));
    this._rows = rows;
    items.forEach((it, i) => rows.get(keys[i]).set(it));
    const none = failures.length ? 'No downloads from the plugins that answered.' : 'No downloads right now.';
    if (items.length && keys.length === had.length && keys.every((k, i) => k === had[i])) return;
    this._list.replaceChildren(items.length
      ? el('div', { class: 'card rows' }, [...rows.values()].map((r) => r.node))
      : el('div', { class: 'card muted', text: none }));
  }

  /** `it`'s row, by `names`: its `node`, and `set` to show it as it is now. */
  row(it, removable, names) {
    const host = this.palantarr;
    const plugin = names.plugins[it.plugin] || it.plugin;
    const title = el('div', { class: 'row-title' });
    const meta = el('div', { class: 'row-sub' });
    const error = el('div', { class: 'text-xs text-err' });
    const note = el('div', { class: 'text-xs ac-note' });
    const fill = el('div', { class: 'ac-fill' });
    const bar = el('div', { class: 'ac-bar' }, fill);
    const percent = el('span', { class: 'muted ac-pct' });
    const status = el('span', { class: 'tag' });
    const removeBtn = removable ? el('button', {
      class: 'btn btn-xs',
      type: 'button',
      text: 'Remove',
      onclick: async () => {
        removeBtn.disabled = true;
        try {
          await host.call('POST', 'queue/remove', {
            body: { plugin: it.plugin, id: it.id, delete_files: false, media_type: it.media_type || null },
          });
          host.toast(`Removed ${it.title}`);
          this.draw(true);
        } catch (e) {
          console.error('Remove failed:', e);
          host.toast(`Remove failed: ${e.message}`, true);
          removeBtn.disabled = false;
        }
      },
    }) : null;
    const set = (now) => {
      const pct = Math.max(0, Math.min(100, Number(now.progress) || 0));
      title.textContent = now.title;
      meta.textContent = [
        names.types[now.media_type] || now.media_type,
        names.plugins[now.client] || now.client || now.protocol,
        now.listed_by && now.listed_by.length ? `also in ${now.listed_by.map((id) => names.plugins[id] || id).join(', ')}` : '',
        bytes(now.size_bytes),
        now.status === 'downloading' && fmtEta(now.eta_secs) ? `${fmtEta(now.eta_secs)} left` : '',
      ].filter(Boolean).join(' · ');
      error.textContent = now.error || (now.status === 'failed' ? `${plugin} gives no reason` : '');
      note.textContent = now.note || '';
      bar.setAttribute('title', `${pct.toFixed(1)}%`);
      fill.style.width = `${pct}%`;
      percent.textContent = `${Math.round(pct)}%`;
      status.className = `tag ${statusTone(now.status)}`;
      status.textContent = now.status;
    };
    const node = el('div', { class: 'row gap-10 items-center' }, [
      el('div', { class: 'flex-1 min-w-0' }, [title, meta, error, note]),
      bar,
      percent,
      status,
      el('span', { class: 'tag', text: plugin }),
      removeBtn,
    ]);
    return { node, set };
  }
}

if (!customElements.get('palantarr-activity')) {
  customElements.define('palantarr-activity', ActivityView);
}
