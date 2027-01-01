// Unified Discover view (`palantarr-discover`) with cached normalized lists,
// media-type filtering, cover cards, Inspect/Request hooks, and an Admin
// Retention rules panel with dry-run preview.

// The host API's element helper (palantarr.el), set as a screen connects.
let el;

const STYLE = `
palantarr-discover .dc-bar { display: flex; align-items: center; justify-content: space-between; gap: 8px; flex-wrap: wrap; margin-bottom: 10px; }
palantarr-discover .dc-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(190px, 1fr)); gap: 12px; }
palantarr-discover .dc-cover { width: 100%; aspect-ratio: 2 / 3; object-fit: cover; border-radius: 6px; background: var(--bg-elevated); }
palantarr-discover .dc-blank { width: 100%; height: 140px; border-radius: 6px; background: var(--bg-elevated); display: flex; align-items: center; justify-content: center; color: var(--fg-muted); font-size: 12px; }
palantarr-discover .dc-title { font-weight: 600; font-size: 13.5px; }
palantarr-discover .dc-overview { font-size: 11.5px; display: -webkit-box; -webkit-line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden; }
`;

const DEFAULT_TABS = [
  ['trending', 'Trending'],
  ['popular', 'Popular'],
  ['upcoming', 'Upcoming'],
  ['recommended', 'Recommended'],
  ['recent', 'Recent'],
];

class DiscoverView extends HTMLElement {
  constructor() {
    super();
    this.activeTab = 'trending';
    this.activeType = '';
    this.data = null;
    // The notice saying why the lists couldn't be read (logged, with a
    // Retry); null when they were.
    this.loadFailed = null;
    this.loading = false;
    this.typeNames = {};
    // The notice saying why the media types' names couldn't be read; null
    // when they were.
    this.typesFailed = null;
    // The saved rules once read; null until then, and while they can't be
    // (rulesFailed says why): nothing unread is saved over.
    this.rules = null;
    this.rulesFailed = null;
    this.preview = null;
  }

  connectedCallback() {
    el = this.palantarr.el;
    this._slot = this.palantarr.storage ? this.palantarr.storage('discover.state') : null;
    const saved = this._slot && this._slot.getJson();
    if (saved && typeof saved === 'object') {
      if (typeof saved.tab === 'string' && saved.tab) this.activeTab = saved.tab;
      if (typeof saved.type === 'string') this.activeType = saved.type;
    }
    this.loadDiscover(false);
  }

  saveState() {
    if (!this._slot) return;
    const tab = this.activeTab === '__retention__' ? 'trending' : this.activeTab;
    this._slot.setJson({ tab, type: this.activeType });
  }

  typeLabel(id) {
    return this.typeNames[id] || id;
  }

  async loadDiscover(refresh) {
    const host = this.palantarr;
    this.loading = true;
    this.loadFailed = null;
    if (!this.data) {
      this.replaceChildren(el('style', { text: STYLE }), el('div', { class: 'muted', text: refresh ? 'Refreshing discover lists…' : 'Loading discover lists…' }));
    } else {
      this.render();
    }

    try {
      const [data, types] = await Promise.all([
        host.call('GET', 'discover', refresh ? { query: { refresh: '1' } } : {}),
        Object.keys(this.typeNames).length
          ? Promise.resolve(null)
          : host.mediaTypes().then((types) => {
            this.typesFailed = null;
            return types;
          }, (e) => {
            this.typesFailed = host.failed("Couldn't load the media types' names", e, () => this.loadDiscover(false));
            return null;
          }),
      ]);
      if (Array.isArray(types)) {
        const names = {};
        for (const t of types) {
          if (t && t.id) names[t.id] = t.name || t.id;
        }
        this.typeNames = names;
      }
      this.data = data;
      this.loading = false;
    } catch (e) {
      this.loading = false;
      this.loadFailed = host.failed(this.data ? "Couldn't refresh discover" : "Couldn't load discover", e, () => this.loadDiscover(true));
    }
    this.render();
  }

  render() {
    if (!this.data) {
      if (this.loadFailed) this.replaceChildren(el('style', { text: STYLE }), this.loadFailed);
      return;
    }

    const lists = this.data.lists || [];
    const failures = this.data.failures || [];
    const isAdmin = !!this.data.is_admin;

    const tabs = [...DEFAULT_TABS];
    for (const l of lists) {
      if (!tabs.some(([id]) => id === l.id)) {
        tabs.push([l.id, l.label || l.id]);
      }
    }
    if (isAdmin) {
      tabs.push(['__retention__', 'Retention rules']);
    }

    const tabButtons = tabs.map(([id, label]) => el('button', {
      class: `btn btn-xs${this.activeTab === id ? ' btn-primary' : ''}`,
      type: 'button',
      text: label,
      onclick: async () => {
        this.activeTab = id;
        this.saveState();
        if (id === '__retention__' && this.rules === null) {
          await this.loadRules();
        }
        this.render();
      },
    }));

    const refreshBtn = el('button', {
      class: 'btn btn-xs',
      type: 'button',
      text: this.loading ? 'Refreshing…' : '↻ Refresh',
      ...(this.loading ? { disabled: '' } : {}),
      onclick: () => this.loadDiscover(true),
    });

    const tabBar = el('div', { class: 'dc-bar' }, [
      el('div', { class: 'flex gap-6 flex-wrap' }, tabButtons),
      this.activeTab !== '__retention__' ? refreshBtn : null,
    ]);

    const nodes = [tabBar];

    if (this.loadFailed && this.activeTab !== '__retention__') nodes.push(el('div', { class: 'mb-10' }, [this.loadFailed]));

    if (this.typesFailed && this.activeTab !== '__retention__') nodes.push(el('div', { class: 'mb-10' }, [this.typesFailed]));

    if (failures.length && this.activeTab !== '__retention__') {
      nodes.push(this.palantarr.unanswered(failures));
    }

    if (this.activeTab === '__retention__' && isAdmin) {
      nodes.push(this.renderRetentionPanel());
    } else {
      const current = lists.find((l) => l.id === this.activeTab);
      const allTabItems = current ? (current.items || []) : [];

      // Collect all media types present across loaded lists so the filter bar stays stable across tabs.
      const presentTypes = [];
      const tabCounts = new Map();
      for (const l of lists) {
        for (const it of l.items || []) {
          if (it.media_type && !presentTypes.includes(it.media_type)) presentTypes.push(it.media_type);
        }
      }
      for (const it of allTabItems) {
        if (it.media_type) tabCounts.set(it.media_type, (tabCounts.get(it.media_type) || 0) + 1);
      }
      presentTypes.sort((a, b) => this.typeLabel(a).localeCompare(this.typeLabel(b)));

      if (this.activeType && !presentTypes.includes(this.activeType)) {
        this.activeType = '';
      }

      if (presentTypes.length > 0) {
        const chips = [
          el('button', {
            class: `chip${this.activeType === '' ? ' active' : ''}`,
            type: 'button',
            text: `All (${allTabItems.length})`,
            onclick: () => {
              this.activeType = '';
              this.saveState();
              this.render();
            },
          }),
          ...presentTypes.map((mt) => el('button', {
            class: `chip${this.activeType === mt ? ' active' : ''}`,
            type: 'button',
            text: `${this.typeLabel(mt)} (${tabCounts.get(mt) || 0})`,
            onclick: () => {
              this.activeType = this.activeType === mt ? '' : mt;
              this.saveState();
              this.render();
            },
          })),
        ];
        nodes.push(el('div', { class: 'chips', role: 'group', 'aria-label': 'Filter by media type' }, chips));
      }

      const items = this.activeType ? allTabItems.filter((it) => it.media_type === this.activeType) : allTabItems;

      if (!items.length) {
        const emptyText = this.activeType && allTabItems.length
          ? `No ${this.typeLabel(this.activeType)} items in this list.`
          : 'No items in this list yet. Install or enable a plugin offering the discover capability.';
        nodes.push(el('div', { class: 'card muted', text: emptyText }));
      } else {
        const grid = el('div', { class: 'dc-grid' }, items.map((it) => {
          const blank = () => el('div', { class: 'dc-blank', text: this.typeLabel(it.media_type) });
          const cover = this.palantarr.picture(it.image, { of: it.title, class: 'dc-cover', cover: true, instead: blank });
          const sources = Array.isArray(it.sources) && it.sources.length ? it.sources.join(', ') : it.plugin;
          return el('div', { class: 'card flex flex-col gap-8 p-10' }, [
            cover,
            el('div', { class: 'dc-title', text: it.title }),
            el('div', { class: 'muted text-xs', text: [it.year, this.typeLabel(it.media_type), sources].filter(Boolean).join(' · ') }),
            it.overview ? el('div', { class: 'muted dc-overview', text: it.overview }) : null,
            el('div', { class: 'flex gap-6 items-center mt-auto' }, [
              it.in_library ? el('span', { class: 'tag ok', text: 'In library' }) : el('button', { type: 'button', class: 'btn btn-xs btn-primary', text: 'Request / Find', onclick: () => this.palantarr.showItem(it) }),
              it.link && /^https?:/i.test(it.link) ? el('a', { class: 'btn btn-xs', href: it.link, target: '_blank', rel: 'noopener noreferrer', text: 'Open' }) : null,
            ]),
          ]);
        }));
        nodes.push(grid);
      }
    }

    this.replaceChildren(el('style', { text: STYLE }), el('div', {}, nodes));
  }

  async loadRules() {
    const host = this.palantarr;
    try {
      const res = await host.call('GET', 'retention/rules');
      this.rules = Array.isArray(res.rules) ? res.rules : [];
      this.rulesFailed = null;
    } catch (e) {
      this.rules = null;
      this.rulesFailed = host.failed("Couldn't load retention rules", e, async () => {
        await this.loadRules();
        this.render();
      });
    }
  }

  renderRetentionPanel() {
    if (this.rules === null) return this.rulesFailed || el('div', { class: 'muted', text: 'Loading retention rules…' });
    const host = this.palantarr;
    const rules = this.rules;
    const feedback = el('span', { class: 'muted text-sm' });

    const ruleRows = rules.map((r, idx) => {
      const nameIn = el('input', { class: 'field-input', value: r.name || '', placeholder: 'Rule name', oninput: (e) => { r.name = e.target.value; } });
      const mtIn = el('input', { class: 'field-input max-w-120', value: r.media_type || '', placeholder: 'media_type (any)', oninput: (e) => { r.media_type = e.target.value.trim() || null; } });
      const daysIn = el('input', { class: 'field-input max-w-90', type: 'number', value: r.min_days_since_watched ?? '', placeholder: 'Days', oninput: (e) => { r.min_days_since_watched = e.target.value ? Number(e.target.value) : null; } });
      const sizeIn = el('input', { class: 'field-input max-w-90', type: 'number', step: '0.5', value: r.min_size_gb ?? '', placeholder: 'Min GB', oninput: (e) => { r.min_size_gb = e.target.value ? Number(e.target.value) : null; } });
      const watchedBox = el('input', { type: 'checkbox', ...(r.require_watched ? { checked: '' } : {}), onchange: (e) => { r.require_watched = !!e.target.checked; } });
      const dryBox = el('input', { type: 'checkbox', ...(r.dry_run !== false ? { checked: '' } : {}), onchange: (e) => { r.dry_run = !!e.target.checked; } });
      const enBox = el('input', { type: 'checkbox', ...(r.enabled !== false ? { checked: '' } : {}), onchange: (e) => { r.enabled = !!e.target.checked; } });

      return el('div', { class: 'row gap-8 flex-wrap items-center' }, [
        el('label', { class: 'inline-flex gap-4 text-sm' }, [enBox, el('span', { text: 'On' })]),
        nameIn,
        mtIn,
        daysIn,
        sizeIn,
        el('label', { class: 'inline-flex gap-4 text-sm' }, [watchedBox, el('span', { text: 'Watched' })]),
        el('label', { class: 'inline-flex gap-4 text-sm' }, [dryBox, el('span', { text: 'Dry run' })]),
        el('button', {
          class: 'btn btn-xs',
          type: 'button',
          text: 'Remove',
          onclick: () => {
            rules.splice(idx, 1);
            this.render();
          },
        }),
      ]);
    });

    const addBtn = el('button', {
      class: 'btn btn-xs',
      type: 'button',
      text: '+ Add rule',
      onclick: () => {
        rules.push({
          id: `rule-${Date.now()}`,
          name: 'Watched > 30 days',
          enabled: true,
          media_type: null,
          min_days_since_watched: 30,
          require_watched: true,
          min_size_gb: null,
          dry_run: true,
        });
        this.render();
      },
    });

    const previewBtn = el('button', {
      class: 'btn btn-xs',
      type: 'button',
      text: 'Preview matches',
      onclick: async () => {
        feedback.textContent = 'Running preview…';
        try {
          this.preview = await host.call('POST', 'retention/preview', { body: { rules } });
          this.render();
        } catch (e) {
          feedback.textContent = e.message || String(e);
        }
      },
    });

    const saveBtn = el('button', {
      class: 'btn btn-xs btn-primary',
      type: 'button',
      text: 'Save rules',
      onclick: async () => {
        feedback.textContent = 'Saving…';
        try {
          await host.call('POST', 'retention/rules', { body: { rules } });
          feedback.textContent = 'Saved.';
          if (host.toast) host.toast('Retention rules saved');
        } catch (e) {
          feedback.textContent = e.message || String(e);
        }
      },
    });

    const previewNode = this.preview ? el('div', { class: 'card mt-10' }, [
      el('h4', { class: 'm-0 mb-8', text: `Preview: ${(this.preview.candidates || []).length} match(es) out of ${this.preview.watched_count || 0} watched item(s)` }),
      (this.preview.candidates || []).length
        ? el('div', { class: 'rows' }, (this.preview.candidates || []).map((c) => el('div', { class: 'row gap-8' }, [
          el('span', { class: `tag ${c.dry_run ? '' : 'err'}`, text: c.dry_run ? 'Dry run' : 'Will delete' }),
          el('span', { class: 'row-title', text: c.title }),
          el('span', { class: 'row-sub', text: `${c.rule_name} · ${(c.reasons || []).join(', ')}` }),
        ])))
        : el('div', { class: 'muted', text: 'No items matched.' }),
    ]) : null;

    return el('div', {}, [
      el('div', { class: 'card flex flex-col gap-10' }, [
        el('div', { class: 'flex gap-8 items-center flex-wrap' }, [addBtn, previewBtn, saveBtn, feedback]),
        rules.length ? el('div', { class: 'rows' }, ruleRows) : el('div', { class: 'muted', text: 'No retention rules configured yet. Rules default to dry-run.' }),
      ]),
      previewNode,
    ]);
  }
}

if (!customElements.get('palantarr-discover')) {
  customElements.define('palantarr-discover', DiscoverView);
}
