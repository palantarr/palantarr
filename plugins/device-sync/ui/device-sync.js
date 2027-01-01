// Device folders (`palantarr-device-sync`): each folder kept titles are
// copied to, the file being worked on with its step, bytes and percent,
// and what waits and why; and each folder of the user's own files, with
// what they may choose for one that waits. Everything goes through the host API,
// `this.palantarr`.

/** How often the page reads how things stand, while it's open. */
const EVERY = 5000;
/** Between one pass asked for and the next: the job may be making its own. */
const BETWEEN = 1000;

// The host API's element helper (palantarr.el), set as the screen connects.
let el;

class DeviceSyncView extends HTMLElement {
  async connectedCallback() {
    el = this.palantarr.el;
    this.replaceChildren(el('div', { class: 'muted', text: 'Loading the folders…' }));
    try {
      this.types = await this.palantarr.mediaTypes();
    } catch (e) {
      console.error("The media types' names couldn't be read: their ids are shown", e);
    }
    await this.read();
    this.timer = setInterval(() => this.read(), EVERY);
  }

  disconnectedCallback() {
    clearInterval(this.timer);
    this.gone = true;
  }

  /** Reads how things stand, unless a pass asked for here is saying so. */
  async read() {
    if (this.busy) return;
    try {
      this.draw(await this.ask('GET', 'status'));
    } catch (e) {
      this.unread(e, () => this.read());
    }
  }

  /** `call`s, and then asks how far the server is with what's here: after,
   *  so a file sent meanwhile is counted by one or the other. */
  async ask(...call) {
    const status = await this.palantarr.call(...call);
    if (!(status.shared || []).length) return status;
    try {
      return { ...status, server: await this.palantarr.following() };
    } catch (e) {
      console.error("What is on the server couldn't be read", e);
      return { ...status, unknown: String(e.message || e) };
    }
  }

  unread(e, retry) {
    this.replaceChildren(this.palantarr.failed("Couldn't read the folders", e, retry));
  }

  /** `path` with `body`, then passes for as long as there's more to do,
   *  each drawn as it ends; Sync now first has this device look at what
   *  its server holds. */
  async run(path, body = {}) {
    if (this.busy) return;
    this.busy = true;
    if (this.status) this.draw(this.status);
    try {
      if (path === 'sync') await this.look();
      let status = await this.ask('POST', path, { body });
      while (status.more && !this.gone) {
        this.draw(status);
        await new Promise((r) => setTimeout(r, BETWEEN));
        if (this.gone) return;
        status = await this.ask('POST', 'sync', { body: {} });
      }
      this.busy = false;
      this.draw(status);
    } catch (e) {
      this.busy = false;
      this.unread(e, () => this.read());
    }
  }

  /** The server's titles and files as they are now. One out of reach is
   *  said by how things stand after. */
  async look() {
    try {
      await this.palantarr.following({ look: true });
    } catch (e) {
      console.warn("The server's library couldn't be looked at again", e);
    }
  }

  /** Draws how things stand, the focus kept on the button it was on: on the
   *  first, once that one is gone. */
  draw(status) {
    const on = this.contains(document.activeElement) ? document.activeElement.dataset.at : null;
    if (on) this.at = on;
    this.show(status);
    // A frame without the focus can’t take it: the place is kept until then.
    if (!this.at || this.busy || !document.hasFocus()) return;
    const buttons = [...this.querySelectorAll('button')];
    (buttons.find((b) => b.dataset.at === this.at) || buttons.find((b) => b.dataset.at === 'sync')).focus();
    this.at = null;
  }

  show(status) {
    this.status = status;
    const shared = status.shared || [];
    const waits = (status.unplaced || []).length || shared.some((s) => s.error || s.waiting.length) || status.folders.some((f) => f.error || f.files.some((x) => x.why));
    const button = (text, path, primary) => el('button', {
      class: `btn btn-sm${primary ? ' btn-primary' : ''}`, type: 'button', text, 'data-at': path, disabled: !!this.busy, onclick: () => this.run(path),
    });
    const head = el('div', { class: 'flex gap-8 items-center justify-between flex-wrap mb-12' }, [
      el('div', { class: 'muted', role: 'status', text: this.summary(status) }),
      el('div', { class: 'flex gap-8' }, [waits || status.error ? button('Retry', 'retry') : null, button('Sync now', 'sync', true)]),
    ]);
    this.replaceChildren(...[
      head,
      this.reached(status),
      status.error ? el('div', { class: 'notice mb-12', text: `${shared.length ? 'Not everything' : 'Nothing'} was synced: ${status.error}` }) : null,
      ...status.folders.map((f) => this.folder(f)),
      ...shared.map((s) => this.shared(s)),
      (status.unplaced || []).length ? el('div', { class: 'card p-12 mb-10' }, [
        el('strong', { text: 'Not placed' }),
        ...status.unplaced.map((u) => el('div', { class: 'py-4' }, [
          el('div', { class: 'break-all', text: u.name }), el('div', { class: 'muted', text: u.why }),
        ])),
      ]) : null,
    ].filter(Boolean));
  }

  summary(status) {
    const shared = status.shared || [];
    if (!status.folders.length && !shared.length) return 'No folder is set: add one in this plugin’s settings.';
    if (this.busy) return 'Syncing…';
    if (!status.folders.length) return status.whom_for ? `${status.whom_for}’s own files are looked at every few seconds, and sent as they change.` : 'Sync now starts it: one user per device.';
    const files = status.folders.reduce((n, f) => n + f.placed, 0);
    const whose = status.whom_for ? `What ${status.whom_for} keeps offline is synced by itself.` : 'Sync now starts it, for what you keep offline: one user per device.';
    return `${files} file(s) placed. ${whose}`;
  }

  /** Whether what's in the user's own folders is on their server, so the
   *  device can be put to sleep. Nothing where none is followed. */
  reached({ shared = [], server, unknown, whom_for: whom }) {
    const said = (dot, text) => el('div', { class: 'flex gap-8 items-center mb-12', role: 'status' }, [el('span', { class: `doctor-dot ${dot}` }), el('span', { text })]);
    if (unknown) return said('red', `Whether your files are on your server couldn’t be read: ${unknown}`);
    if (!server) return null;
    const left = shared.reduce((n, s) => n + (s.unsent || 0), 0) + server.pending;
    if (left && !whom) return said('amber', `Not on your server yet: ${left} change(s). Press Sync now to start.`);
    if (left) {
      return said('amber', server.error ? `Not on your server yet: ${left} change(s). It couldn’t be reached: ${server.error}. They go once it can be.`
        : `Not on your server yet: ${left} change(s). Keep this device awake until they are.`);
    }
    if (server.uncounted || shared.some((s) => s.error || s.waiting.some((x) => !x.offers.length))) return said('amber', 'Not everything here is on your server: see below why.');
    return said('green', 'Everything here is on your server: this device can sleep.');
  }

  /** A media type's name, or its id until it's known. */
  typeName(id) {
    return ((this.types || []).find((t) => t.id === id) || { name: id }).name;
  }

  /** What the copies replaced in folder `f` hold. */
  recycled(f) {
    const bytes = this.palantarr.bytes(f.recycled_bytes);
    return f.recycled_unread ? `at least ${bytes} (some couldn’t be read)` : bytes;
  }

  folder(f) {
    return el('div', { class: 'card p-12 mb-10' }, [
      el('div', { class: 'flex gap-8 items-baseline flex-wrap' }, [
        el('strong', { class: 'break-all', text: f.folder }),
        el('span', { class: 'muted', text: `${this.typeName(f.media_type)} · ${f.placed} file(s) placed · ${this.palantarr.bytes(f.placed_bytes)}` }),
      ]),
      f.recycled_bytes || f.recycled_unread ? el('div', { class: 'muted', text: `Replaced copies in .palantarr-recycled hold ${this.recycled(f)}: delete them to free it.` }) : null,
      f.error ? el('div', { class: 'notice', text: `Not synced: ${f.error}` }) : null,
      ...f.files.map((x) => this.file(x)),
    ]);
  }

  /** A folder of the user's own files. */
  shared(s) {
    const button = (text, at, onclick) => el('button', { class: 'btn btn-sm', type: 'button', text, 'data-at': [s.name, ...at].join('\n'), disabled: !!this.busy, onclick });
    return el('div', { class: 'card p-12 mb-10' }, [
      el('div', { class: 'flex gap-8 items-baseline flex-wrap' }, [
        el('strong', { class: 'break-all', text: s.name }),
        el('span', { class: 'muted break-all', text: s.folder }),
        el('span', { class: 'muted', text: `${s.in_step} file(s) the same on this device and the server` }),
      ]),
      s.recycled_bytes || s.recycled_unread ? el('div', { class: 'muted', text: `What was replaced is in .palantarr-recycled: ${this.recycled(s)}. Delete it to free the room.` }) : null,
      s.error ? el('div', { class: 'notice', text: `Not synced: ${s.error}` }) : null,
      s.emptied ? button('Start again', [], () => this.run('restart', { name: s.name })) : null,
      ...s.waiting.map((x) => el('div', { class: 'py-6' }, [
        el('div', { class: 'break-all', text: x.path }),
        el('div', { class: 'muted', text: `Waiting: ${x.why}` }),
        x.offers.length ? el('div', { class: 'flex gap-8 flex-wrap mt-4' }, x.offers.map((o) => button(this.offered(o), [x.path, o.keep], () => this.choose(s, x, o)))) : null,
      ])),
    ]);
  }

  /** What an offer's button says. */
  offered(o) {
    if (o.size == null) return o.said;
    const when = o.stored_at ? `, stored ${new Date(o.stored_at).toLocaleString()}` : '';
    return `Keep: ${o.said} (${this.palantarr.bytes(o.size)}${when})`;
  }

  async choose(s, x, o) {
    if (o.said.startsWith('Delete') && !await this.palantarr.confirm(`${o.said}: ${x.path}? On your other devices it’s moved to .palantarr-recycled.`)) return;
    await this.run('choose', { name: s.name, path: x.path, keep: o.keep });
  }

  file(x) {
    const { bytes } = this.palantarr;
    const total = x.total_bytes || 0;
    const percent = total ? Math.floor((x.done_bytes / total) * 100) : 0;
    return el('div', { class: 'py-6' }, [
      el('div', { class: 'break-all', text: x.path }),
      x.step ? el('div', { class: 'flex gap-8 items-center flex-wrap' }, [
        el('progress', { max: String(total || 1), value: x.done_bytes, 'aria-label': `${x.step}: ${x.path}` }),
        el('span', { class: 'muted', text: `${x.step} · ${bytes(x.done_bytes)} of ${bytes(total)} · ${percent}%` }),
      ]) : null,
      x.why ? el('div', { class: 'muted', text: `Waiting: ${x.why}` }) : null,
    ]);
  }
}

customElements.define('palantarr-device-sync', DeviceSyncView);
