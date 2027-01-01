// Unified History timeline (`palantarr-history`) across all plugins offering
// the `history` capability, with event-type and source-plugin filters.

// The host API's element helper (palantarr.el), set as a screen connects.
let el;

const EVENT_TYPES = [
  ['', 'All'],
  ['grabbed', 'Grabbed'],
  ['imported', 'Imported'],
  ['failed', 'Failed'],
  ['deleted', 'Deleted'],
];

function toneFor(eventType) {
  if (eventType === 'imported') return 'ok';
  if (eventType === 'failed') return 'err';
  if (eventType === 'deleted') return 'warn';
  return '';
}

class HistoryView extends HTMLElement {
  constructor() {
    super();
    this.eventType = '';
    this.pluginFilter = '';
  }

  connectedCallback() {
    el = this.palantarr.el;
    this.draw();
  }

  async draw() {
    const host = this.palantarr;
    this.replaceChildren(el('div', { class: 'muted', text: 'Loading history…' }));
    const query = { limit: '100' };
    if (this.eventType) query.event_type = this.eventType;
    if (this.pluginFilter) query.plugin = this.pluginFilter;

    let data;
    try {
      data = await host.call('GET', 'history', { query });
    } catch (e) {
      this.replaceChildren(host.failed("Couldn't load history", e, () => this.draw()));
      return;
    }

    const items = data.items || [];
    const failures = data.failures || [];
    const plugins = [...new Set(items.map((i) => i.plugin))].sort();
    if (this.pluginFilter && !plugins.includes(this.pluginFilter)) {
      plugins.push(this.pluginFilter);
    }

    const pills = el('div', { class: 'flex gap-6 flex-wrap items-center' }, EVENT_TYPES.map(([val, label]) => el('button', {
      class: `btn btn-xs${this.eventType === val ? ' btn-primary' : ''}`,
      type: 'button',
      text: label,
      onclick: () => {
        this.eventType = val;
        this.draw();
      },
    })));

    const pluginSel = el('select', {
      class: 'view-select',
      onchange: (e) => {
        this.pluginFilter = e.target.value;
        this.draw();
      },
    }, [
      el('option', { value: '', ...(this.pluginFilter === '' ? { selected: '' } : {}), text: 'All plugins' }),
      ...plugins.map((p) => el('option', { value: p, ...(this.pluginFilter === p ? { selected: '' } : {}), text: p })),
    ]);

    const nodes = [
      el('div', { class: 'flex justify-between items-center gap-8 flex-wrap mb-10' }, [
        pills,
        el('div', { class: 'flex gap-6 items-center' }, [
          pluginSel,
          el('button', { class: 'btn btn-xs', type: 'button', text: 'Refresh', onclick: () => this.draw() }),
        ]),
      ]),
    ];

    if (failures.length) {
      nodes.push(this.palantarr.unanswered(failures));
    }

    if (!items.length) {
      nodes.push(el('div', { class: 'card muted', text: 'No history events match these filters.' }));
    } else {
      const rows = items.map((it) => {
        const sub = [it.media_type, it.quality, it.details].filter(Boolean).join(' · ');
        return el('div', { class: 'row gap-10 items-center' }, [
          el('span', { class: `tag ${toneFor(it.event_type)}`, text: it.event_type }),
          el('div', { class: 'flex-1 min-w-0' }, [
            el('div', { class: 'row-title', text: it.title }),
            sub ? el('div', { class: 'row-sub', text: sub }) : null,
          ]),
          el('span', { class: 'tag', text: it.plugin }),
          el('span', { class: 'muted text-xs', text: String(it.at || '').replace('T', ' ').slice(0, 19) }),
        ]);
      });
      nodes.push(el('div', { class: 'card rows' }, rows));
    }

    this.replaceChildren(el('div', {}, nodes));
  }
}

if (!customElements.get('palantarr-history')) {
  customElements.define('palantarr-history', HistoryView);
}
