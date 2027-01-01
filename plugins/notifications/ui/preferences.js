// Per-user notification preferences section (`settings.section` fill).

// The host API's element helper (palantarr.el), set as a screen connects.
let el;

const CATEGORIES = [
  ['requests', 'Requests (created, approved, declined, available)'],
  ['media', 'Media library updates (newly added / available)'],
  ['downloads', 'Download failures'],
  ['jobs', 'Scheduled job failures'],
  ['follows', 'Followed items becoming available'],
];

class NotificationPreferences extends HTMLElement {
  async connectedCallback() {
    el = this.palantarr.el;
    this.draw();
  }

  async draw() {
    const host = this.palantarr;
    this.replaceChildren(el('div', { class: 'muted', text: 'Loading notification preferences…' }));
    let prefs;
    try {
      const res = await host.call('GET', 'preferences');
      prefs = res.preferences || {};
    } catch (e) {
      this.replaceChildren(host.failed("Couldn't load preferences", e, () => this.draw()));
      return;
    }

    const enabledBox = el('input', { type: 'checkbox', ...(prefs.enabled !== false ? { checked: '' } : {}) });
    const modeSel = el('select', { class: 'field-input' }, [
      el('option', { value: 'instant', ...(prefs.mode !== 'digest' ? { selected: '' } : {}), text: 'Instant alerts' }),
      el('option', { value: 'digest', ...(prefs.mode === 'digest' ? { selected: '' } : {}), text: 'Periodic digest (batched every 15m)' }),
    ]);

    const selectedCats = new Set(Array.isArray(prefs.categories) ? prefs.categories : CATEGORIES.map(([id]) => id));
    const catInputs = new Map();
    const catList = el('div', { class: 'flex flex-col gap-6 mt-6' }, CATEGORIES.map(([id, label]) => {
      const box = el('input', { type: 'checkbox', ...(selectedCats.has(id) ? { checked: '' } : {}) });
      catInputs.set(id, box);
      return el('label', { class: 'flex items-center gap-8 text-md' }, [box, el('span', { text: label })]);
    }));

    const quietStart = el('input', {
      type: 'text',
      class: 'field-input max-w-120',
      placeholder: '22:00',
      value: prefs.quiet_start_utc || '',
    });
    const quietEnd = el('input', {
      type: 'text',
      class: 'field-input max-w-120',
      placeholder: '07:00',
      value: prefs.quiet_end_utc || '',
    });
    const webhookIn = el('input', {
      type: 'url',
      class: 'field-input',
      placeholder: 'https://example.com/my-webhook (optional)',
      value: prefs.personal_webhook_url || '',
    });

    const status = el('span', { class: 'muted text-sm' });
    const saveBtn = el('button', {
      class: 'btn btn-primary btn-xs',
      type: 'button',
      text: 'Save preferences',
      onclick: async () => {
        status.textContent = 'Saving…';
        const categories = [...catInputs.entries()].filter(([, box]) => box.checked).map(([id]) => id);
        const body = {
          enabled: !!enabledBox.checked,
          mode: modeSel.value,
          categories,
          quiet_start_utc: quietStart.value.trim() || null,
          quiet_end_utc: quietEnd.value.trim() || null,
          personal_webhook_url: webhookIn.value.trim() || null,
        };
        try {
          await host.call('POST', 'preferences', { body });
          status.textContent = 'Saved.';
          if (host.toast) host.toast('Notification preferences saved');
        } catch (e) {
          status.textContent = e.message || String(e);
        }
      },
    });

    this.replaceChildren(el('div', { class: 'card flex flex-col gap-12' }, [
      el('label', { class: 'flex items-center gap-8 text-strong' }, [
        enabledBox,
        el('span', { text: 'Enable personal notifications' }),
      ]),
      el('label', { class: 'field' }, [
        el('span', { class: 'muted', text: 'Delivery mode' }),
        modeSel,
      ]),
      el('div', {}, [
        el('div', { class: 'muted text-sm', text: 'Event categories' }),
        catList,
      ]),
      el('div', {}, [
        el('div', { class: 'muted text-sm mb-4', text: 'Quiet hours (UTC, HH:MM — notifications defer to digest while active)' }),
        el('div', { class: 'flex items-center gap-8' }, [
          quietStart,
          el('span', { class: 'muted', text: 'to' }),
          quietEnd,
        ]),
      ]),
      el('label', { class: 'field' }, [
        el('span', { class: 'muted', text: 'Personal webhook URL (optional)' }),
        webhookIn,
      ]),
      el('div', { class: 'flex items-center gap-10' }, [saveBtn, status]),
    ]));
  }
}

if (!customElements.get('palantarr-notification-preferences')) {
  customElements.define('palantarr-notification-preferences', NotificationPreferences);
}
