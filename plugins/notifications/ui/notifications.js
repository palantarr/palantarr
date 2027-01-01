// Admin view for the notifications plugin: channel status, test send,
// digest flush, and recent delivery logs.

// The host API's element helper (palantarr.el), set as a screen connects.
let el;

class NotificationsAdmin extends HTMLElement {
  async connectedCallback() {
    el = this.palantarr.el;
    this.draw();
  }

  async draw() {
    const host = this.palantarr;
    this.replaceChildren(el('div', { class: 'muted', text: 'Loading notifications…' }));
    let data;
    try {
      data = await host.call('GET', 'logs');
    } catch (e) {
      this.replaceChildren(host.failed("Couldn't load notifications", e, () => this.draw()));
      return;
    }

    const channels = data.channels || [];
    const logs = data.logs || [];
    const pending = data.pending_digests || 0;
    // What the last test or flush said, kept across the redraw after it.
    const feedback = el('div', { class: 'muted text-sm', text: this._said || '' });
    this._said = null;

    const testAllBtn = el('button', {
      class: 'btn btn-xs btn-primary',
      type: 'button',
      text: 'Send test to all enabled',
      onclick: async () => {
        feedback.textContent = 'Sending test notification…';
        try {
          const res = await host.call('POST', 'test', {});
          const okCount = (res.results || []).filter((r) => r.ok).length;
          this._said = `Test finished: ${okCount}/${(res.results || []).length} succeeded.`;
          this.draw();
        } catch (e) {
          feedback.textContent = e.message || String(e);
        }
      },
    });

    const flushBtn = el('button', {
      class: 'btn btn-xs',
      type: 'button',
      text: `Flush digests (${pending})`,
      onclick: async () => {
        feedback.textContent = 'Flushing digests…';
        try {
          const res = await host.call('POST', 'digest/flush', {});
          this._said = res.message || 'Done.';
          this.draw();
        } catch (e) {
          feedback.textContent = e.message || String(e);
        }
      },
    });

    const channelRows = channels.length
      ? channels.map((c) => el('div', { class: 'row' }, [
        el('span', { class: 'row-title', text: c.name }),
        el('span', { class: 'tag', text: c.kind }),
        el('span', { class: `tag ${c.enabled ? 'ok' : 'warn'}`, text: c.enabled ? 'Enabled' : 'Disabled' }),
        c.events ? el('span', { class: 'row-sub', text: `Filter: ${c.events}` }) : null,
        el('button', {
          class: 'btn btn-xs',
          type: 'button',
          text: 'Test',
          onclick: async () => {
            feedback.textContent = `Testing ${c.name}…`;
            try {
              const res = await host.call('POST', 'test', { body: { channel: c.name } });
              const first = (res.results || [])[0];
              this._said = first ? first.message : 'Sent.';
              this.draw();
            } catch (e) {
              feedback.textContent = e.message || String(e);
            }
          },
        }),
      ]))
      : [el('div', { class: 'muted', text: 'No channels configured yet. Add channels under Plugins → Notifications → Settings.' })];

    const logRows = logs.length
      ? logs.map((l) => el('div', { class: 'row' }, [
        el('span', { class: `tag ${l.ok ? 'ok' : 'err'}`, text: l.ok ? 'OK' : 'Failed' }),
        el('span', { class: 'row-title', text: `${l.channel} (${l.kind})` }),
        el('span', { class: 'row-sub', text: l.error ? `${l.event_kind} · ${l.error}` : l.event_kind }),
        el('span', { class: 'muted text-xs', text: String(l.at || '').replace('T', ' ').slice(0, 19) }),
      ]))
      : [el('div', { class: 'muted', text: 'No deliveries recorded yet.' })];

    this.replaceChildren(
      el('div', { class: 'flex flex-col gap-14' }, [
        el('div', { class: 'flex items-center gap-8 flex-wrap' }, [
          testAllBtn,
          flushBtn,
          el('button', { class: 'btn btn-xs', type: 'button', text: 'Refresh', onclick: () => this.draw() }),
          feedback,
        ]),
        el('div', { class: 'card' }, [
          el('h3', { class: 'm-0 mb-8', text: 'Configured channels' }),
          el('div', { class: 'rows' }, channelRows),
        ]),
        el('div', { class: 'card' }, [
          el('h3', { class: 'm-0 mb-8', text: 'Recent delivery log' }),
          el('div', { class: 'rows' }, logRows),
        ]),
      ]),
    );
  }
}

if (!customElements.get('palantarr-notifications')) {
  customElements.define('palantarr-notifications', NotificationsAdmin);
}
