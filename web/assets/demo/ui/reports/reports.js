// The reports plugin's view, over the plugins' data:
// the reports on the left (yours, built-in, and every installed plugin's canned
// reports); the selected one's editor on the right, with a live preview and
// 1-click chart/view switcher, drawn by draw.js.

const OPS = [['eq', '='], ['ne', '≠'], ['in', 'in'], ['contains', 'contains'], ['gt', '>'], ['lt', '<']];
const SORTS = [
  ['auto', 'Auto'],
  ['desc', 'Highest first'],
  ['asc', 'Lowest first'],
  ['label_asc', 'A → Z'],
  ['label_desc', 'Z → A'],
];
// The most rows a series shows (the engine's cap).
const MAX_LIMIT = 250;
const SOURCES = [['library', 'Library'], ['calendar', 'Calendar']];
const BASE = [['media_type', 'Media type'], ['plugin', 'Plugin'], ['available', 'In library (yes/no)'], ['title', 'Title']];
const CALENDAR_ONLY = [['label', 'What (calendar)'], ['at', 'Date (calendar)']];
const TIME = [['week', 'Week (calendar)'], ['month', 'Month (calendar)']];

const STYLE = `
.palantarr-reports { display: grid; grid-template-columns: 260px minmax(0, 1fr); gap: 16px; align-items: start; }
.palantarr-reports .report-list { display: flex; flex-direction: column; gap: 6px; }
.palantarr-reports .report-card { display: block; width: 100%; padding: 10px 12px; border: 1px solid var(--border); border-radius: var(--radius-md, 8px); background: var(--bg-surface); font: inherit; color: inherit; text-align: left; cursor: pointer; }
.palantarr-reports .report-card.active { border-color: var(--accent-primary); background: var(--selected); }
.palantarr-reports .report-card .name { font-weight: 600; font-size: 13px; display: flex; align-items: center; justify-content: space-between; gap: 6px; }
.palantarr-reports .report-card .render-tag { font-size: 10px; font-weight: 500; color: var(--fg-muted); background: var(--bg-elevated); border: 1px solid var(--border); border-radius: 4px; padding: 1px 5px; text-transform: uppercase; flex: 0 0 auto; }
.palantarr-reports .report-card .desc { display: block; color: var(--fg-muted); font-size: 12px; margin-top: 2px; }
.palantarr-reports .editor { display: grid; grid-template-columns: minmax(280px, 390px) minmax(0, 1fr); gap: 16px; align-items: start; }
.palantarr-reports .form { display: flex; flex-direction: column; gap: 10px; }
.palantarr-reports label.field { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--fg-muted); }
.palantarr-reports .series { border: 1px solid var(--border); border-radius: var(--radius-md, 8px); padding: 10px; display: flex; flex-direction: column; gap: 8px; }
.palantarr-reports .line { display: flex; gap: 6px; align-items: center; flex-wrap: wrap; }
.palantarr-reports .preview { min-height: 140px; }
.palantarr-reports .render-pills { display: flex; flex-wrap: wrap; gap: 4px; margin-bottom: 10px; }
.palantarr-reports .render-pill { font-size: 11px; padding: 3px 8px; border-radius: 6px; border: 1px solid var(--border); background: var(--bg-elevated); color: var(--fg-muted); cursor: pointer; font-family: inherit; }
.palantarr-reports .render-pill:hover { color: var(--fg-primary); border-color: var(--accent-primary); }
.palantarr-reports .render-pill.active { background: var(--accent-primary); color: #fff; border-color: var(--accent-primary); }
.palantarr-reports .savebar { display: flex; gap: 8px; align-items: center; margin-top: 12px; }
@media (max-width: 900px) { .palantarr-reports, .palantarr-reports .editor { grid-template-columns: minmax(0, 1fr); } }
`;

// The host API's element helper (palantarr.el), set as a screen connects.
let el;
// The drawing (draw.js), loaded as a screen connects.
let RENDERS, drawResult, csv;

// A field a series can total or average: a number of its kind.
const summable = (f) => ['number', 'rating', 'bytes'].includes(f.kind);
const put = (node, ...kids) => node.replaceChildren(...kids.filter((k) => k != null));

function select(options, value, onchange, label) {
  return el('select', { class: 'view-select', 'aria-label': label, onchange: (e) => onchange(e.target.value) },
    options.map(([v, t]) => el('option', { value: v, text: t, ...(v === value ? { selected: '' } : {}) })));
}

// ── The view ──────────────────────────────────────────────────────────
const blank = () => ({
  name: '', description: '', render: 'bar', time_range: { kind: 'next', days: 90 },
  series: [{ source: 'library', metric: { kind: 'count' }, group_by: 'media_type', filters: [], sort: 'auto', limit: null, sort_by: null, columns: [] }],
});
const copy = (x) => JSON.parse(JSON.stringify(x));

class ReportsView extends HTMLElement {
  async connectedCallback() {
    el = this.palantarr.el;
    const draw = await this.palantarr.module('draw.js');
    ({ RENDERS, csv } = draw);
    drawResult = draw.drawing(this.palantarr);
    const host = this.palantarr;
    host.injectStyle('reports', STYLE);
    this.classList.add('palantarr-reports');
    this.list = el('div', { class: 'report-list' });
    this.pane = el('div');
    this.replaceChildren(this.list, this.pane);
    // An assistant installed (a plugin offering llm): reports can be drafted
    // from plain English.
    const { values, notice } = await host.readAll({
      'media types': [host.mediaTypes(), []],
      'whether an assistant is installed': [host.call('GET', 'assistant').then((a) => !!a.available), false],
    }, () => this.connectedCallback());
    ({ 'media types': this.types, 'whether an assistant is installed': this.assistant } = values);
    if (notice) this.prepend(notice);
    await this.reload();
    const wanted = (host.params || {}).report;
    this.open([...this.saved, ...this.templates, ...this.pluginReports].find((r) => r.name === wanted) || this.templates[0] || this.pluginReports[0] || null);
  }

  async reload() {
    const all = await this.palantarr.call('GET', 'reports').catch((e) => { this.palantarr.toast(e.message, true); return {}; });
    this.templates = all.templates || [];
    this.pluginReports = all.plugin_reports || [];
    this.datasets = all.datasets || [];
    this.saved = all.saved || [];
    this.failures = all.failures || [];
    this.drawList();
  }

  drawList() {
    const same = (a, b) => a && b && a.name === b.name && !!a.builtin === !!b.builtin && (a.plugin || '') === (b.plugin || '');
    const card = (r) => el('button', { type: 'button', class: 'report-card' + (same(this.current, r) ? ' active' : ''), onclick: () => this.open(r) }, [
      el('span', { class: 'name' }, [
        el('span', { text: r.name }),
        el('span', { class: 'render-tag', text: r.render || 'bar' }),
      ]),
      r.description ? el('span', { class: 'desc', text: r.description }) : null,
    ]);
    const byPlugin = new Map();
    for (const r of this.pluginReports) {
      const k = r.plugin || 'plugin';
      if (!byPlugin.has(k)) byPlugin.set(k, []);
      byPlugin.get(k).push(r);
    }
    const pluginSections = [];
    for (const [plugin, reports] of byPlugin.entries()) {
      const title = plugin.replace(/-integration$/, '').replace(/-/g, ' ').replace(/\b\w/g, (c) => c.toUpperCase());
      pluginSections.push(
        el('div', { class: 'group-head' }, [el('span', { text: title }), el('span', { text: String(reports.length) })]),
        ...reports.map(card),
      );
    }
    // What isn't there is left out: replaceChildren would write `null`.
    this.list.replaceChildren(...[
      this.palantarr.unanswered(this.failures),
      el('button', { class: 'btn btn-primary', type: 'button', text: '+ New report', onclick: () => this.open(null) }),
      this.assistant ? this.draftBox() : null,
      ...(this.saved.length ? [el('div', { class: 'group-head' }, [el('span', { text: 'Yours' }), el('span', { text: String(this.saved.length) })]), ...this.saved.map(card)] : []),
      el('div', { class: 'group-head' }, [el('span', { text: 'Built in' }), el('span', { text: String(this.templates.length) })]),
      ...this.templates.map(card),
      ...pluginSections,
    ].filter(Boolean));
  }

  // Describe a report; the assistant drafts it as a new, unsaved report to
  // preview and change before saving.
  draftBox() {
    const input = el('input', { class: 'field-input', type: 'text', placeholder: 'Or describe one: films added per month…', 'aria-label': 'Describe a report' });
    const go = async () => {
      const question = input.value.trim();
      if (!question) return;
      button.disabled = true;
      button.textContent = 'Drafting…';
      try {
        const { spec } = await this.palantarr.call('POST', 'draft', { body: { question } });
        this.open(null, spec);
        this.palantarr.toast('Drafted: check the preview, then save it');
      } catch (e) {
        this.palantarr.toast(`Couldn't draft it: ${e.message || e}`, true);
      } finally {
        button.disabled = false;
        button.textContent = 'Draft';
      }
    };
    input.addEventListener('keydown', (e) => { if (e.key === 'Enter') go(); });
    const button = el('button', { class: 'btn', type: 'button', text: 'Draft', onclick: go });
    return el('div', { class: 'flex gap-6 my-8' }, [input, button]);
  }

  open(spec, drafted) {
    this.current = spec;
    this.draft = drafted ? copy(drafted) : spec ? copy(spec) : blank();
    this.draft.series.forEach((s) => {
      s.filters = s.filters || [];
      s.metric = s.metric || { kind: 'count' };
      s.columns = s.columns || [];
    });
    this.draft.time_range = this.draft.time_range || { kind: 'next', days: 90 };
    this.baseline = spec ? JSON.stringify(this.draft) : null;
    this.drawList();
    this.preview = el('div', { class: 'preview' });
    this.renderPills = el('div', { class: 'render-pills' });
    this.saveBar = el('div', { class: 'savebar' });
    this.form = el('div', { class: 'form' });
    this.pane.replaceChildren(el('div', { class: 'card editor' }, [
      el('div', {}, [this.form, this.saveBar]),
      el('div', {}, [
        el('div', { class: 'line justify-between mb-8' }, [
          el('h3', { class: 'm-0', text: 'Preview' }),
          el('div', { class: 'line' }, [
            el('button', { class: 'btn btn-xs', type: 'button', text: 'Pin to Home', title: 'Add this report as a widget on Home (keeping the selected chart/view type)', onclick: () => this.pinToHome() }),
            el('button', { class: 'btn btn-xs', type: 'button', text: 'CSV', title: 'Download the result as CSV', onclick: () => this.download() }),
          ]),
        ]),
        this.renderPills,
        this.preview,
      ]),
    ]));
    this.drawRenderPills();
    this.drawForm();
    this.changed(true);
  }

  drawRenderPills() {
    this.renderPills.replaceChildren(...RENDERS.map(([v, lbl]) => el('button', {
      type: 'button',
      class: 'render-pill' + (this.draft.render === v ? ' active' : ''),
      text: lbl,
      onclick: () => {
        this.draft.render = v;
        this.drawRenderPills();
        this.drawForm();
        this.changed(true);
      },
    })));
  }

  sourceOptions(currentSource) {
    const opts = [
      ...SOURCES,
      ...this.datasets.map((ds) => [`dataset:${ds.plugin}:${ds.id}`, `${ds.label} (${ds.plugin})`]),
    ];
    if (currentSource && !opts.some(([v]) => v === currentSource)) {
      opts.push([currentSource, currentSource]);
    }
    return opts;
  }

  fieldChoices(source) {
    if (source && source.startsWith('dataset:')) {
      const parts = source.split(':');
      const plugin = parts[1];
      const id = parts.slice(2).join(':');
      const ds = this.datasets.find((d) => d.plugin === plugin && d.id === id);
      const fields = (ds && ds.fields) || [];
      const hasAt = fields.some((f) => f.id === 'at');
      const all = fields.map((f) => [f.id, f.label]);
      if (!all.some(([fid]) => fid === 'plugin')) all.push(['plugin', 'Plugin']);
      const numeric = fields.filter(summable).map((f) => [f.id, f.label]);
      const groups = [
        ...(hasAt ? TIME : []),
        ...fields.filter((f) => f.group !== false).map((f) => [f.id, f.label]),
      ];
      return { all, numeric, groups };
    }
    const types = this.draft.media_type ? this.types.filter((t) => t.id === this.draft.media_type) : this.types;
    const declared = new Map();
    for (const t of types) for (const f of t.fields || []) if (!declared.has(f.id)) declared.set(f.id, f);
    return {
      all: [...BASE, ...CALENDAR_ONLY, ...[...declared.values()].map((f) => [f.id, f.label])],
      numeric: [...declared.values()].filter(summable).map((f) => [f.id, f.label]),
      groups: [...BASE, ...TIME, ['label', 'What (calendar)'], ...[...declared.values()].filter((f) => f.group !== false).map((f) => [f.id, f.label])],
    };
  }

  drawForm() {
    const d = this.draft;
    const field = (label, control) => el('label', { class: 'field' }, [el('span', { text: label }), control]);
    const input = (value, oninput, attrs = {}) => el('input', { value: value ?? '', oninput: (e) => oninput(e.target.value, e.target), ...attrs, class: `field-input ${attrs.class || ''}`.trim() });
    const usesCalendar = d.series.some((s) => s.source === 'calendar');
    const usesMedia = d.series.some((s) => s.source === 'library' || s.source === 'calendar');
    const seriesBlock = (s, i) => {
      const choices = this.fieldChoices(s.source);
      const isRows = s.metric.kind === 'rows';
      const groupOpts = [['', 'Nothing (one value)'], ...choices.groups];
      if (s.group_by && !groupOpts.some(([v]) => v === s.group_by)) groupOpts.push([s.group_by, s.group_by]);
      const sortByOpts = [['', 'Default order'], ...choices.all];
      if (s.sort_by && !sortByOpts.some(([v]) => v === s.sort_by)) sortByOpts.push([s.sort_by, s.sort_by]);
      const numericOpts = [...choices.numeric];
      if ((s.metric.kind === 'sum' || s.metric.kind === 'average') && s.metric.field && !numericOpts.some(([v]) => v === s.metric.field)) {
        numericOpts.push([s.metric.field, s.metric.field]);
      }
      const measureOpts = [
        ['count', 'Count'],
        ['rows', 'Rows (items)'],
        ...(numericOpts.length ? [['sum', 'Total of'], ['average', 'Average of']] : []),
      ];
      return el('div', { class: 'series' }, [
        el('div', { class: 'line' }, [
          el('strong', { class: 'text-sm', text: `Series ${i + 1}` }),
          input(s.label, (v) => { s.label = v || null; this.changed(); }, { placeholder: 'Label (optional)', class: 'flex-1' }),
          d.series.length > 1 ? el('button', { class: 'icon-btn', type: 'button', title: 'Remove this series', text: '✕', onclick: () => { d.series.splice(i, 1); this.drawForm(); this.changed(); } }) : null,
        ]),
        el('div', { class: 'line' }, [
          select(this.sourceOptions(s.source), s.source, (v) => {
            s.source = v;
            const next = this.fieldChoices(v);
            if ((s.metric.kind === 'sum' || s.metric.kind === 'average') && !next.numeric.some(([f]) => f === s.metric.field)) {
              s.metric = next.numeric.length ? { kind: s.metric.kind, field: next.numeric[0][0] } : { kind: 'count' };
            }
            if (s.group_by && !next.groups.some(([f]) => f === s.group_by)) {
              s.group_by = next.groups.length ? next.groups[0][0] : null;
            }
            s.filters = s.filters.filter((c) => next.all.some(([f]) => f === c.field));
            this.drawForm(); this.changed();
          }, 'Source'),
          select(measureOpts, s.metric.kind, (v) => {
            if (v === 'count' || v === 'rows') s.metric = { kind: v };
            else s.metric = { kind: v, field: (numericOpts[0] || [''])[0] };
            if (v === 'rows' && !['list', 'table', 'plaintext'].includes(d.render)) {
              d.render = 'table';
              this.drawRenderPills();
            }
            this.drawForm(); this.changed();
          }, 'Measure'),
          (s.metric.kind === 'sum' || s.metric.kind === 'average') ? select(numericOpts, s.metric.field, (v) => { s.metric.field = v; this.changed(); }, 'Of field') : null,
          !isRows ? el('span', { class: 'muted text-sm', text: 'by' }) : null,
          !isRows ? select(groupOpts, s.group_by || '', (v) => { s.group_by = v || null; this.changed(); }, 'Group by') : null,
          isRows ? el('span', { class: 'muted text-sm', text: 'sort' }) : null,
          isRows ? select(sortByOpts, s.sort_by || '', (v) => { s.sort_by = v || null; this.changed(); }, 'Sort by') : null,
        ]),
        el('div', { class: 'line' }, [
          el('span', { class: 'muted text-sm', text: 'order' }),
          select(SORTS, s.sort || 'auto', (v) => { s.sort = v === 'auto' ? null : v; this.changed(); }, 'Order'),
          el('span', { class: 'muted text-sm', text: 'limit' }),
          input(s.limit ?? '', (v, box) => {
            const n = parseInt(v, 10);
            s.limit = n > 0 ? Math.min(n, MAX_LIMIT) : null;
            // The box says what applies: more than the most is the most.
            if (box && s.limit && String(s.limit) !== v) box.value = String(s.limit);
            this.changed();
          }, { type: 'number', min: '1', max: String(MAX_LIMIT), placeholder: 'all', class: 'w-80' }),
          isRows ? input((s.columns || []).join(', '), (v) => {
            s.columns = v.split(',').map((c) => c.trim()).filter(Boolean);
            this.changed();
          }, { placeholder: 'columns (comma-separated, optional)', class: 'flex-1 min-w-140' }) : null,
        ]),
        ...s.filters.map((c, j) => {
          const allOpts = [...choices.all];
          if (c.field && !allOpts.some(([v]) => v === c.field)) allOpts.push([c.field, c.field]);
          return el('div', { class: 'line' }, [
            el('span', { class: 'muted text-sm', text: 'where' }),
            select(allOpts, c.field, (v) => { c.field = v; this.changed(); }, 'Filter field'),
            select(OPS, c.op, (v) => { c.op = v; this.changed(); }, 'Comparison'),
            input(c.value, (v) => { c.value = v; this.changed(); }, { class: 'w-120', placeholder: 'value' }),
            el('button', { class: 'icon-btn', type: 'button', title: 'Remove this filter', text: '✕', onclick: () => { s.filters.splice(j, 1); this.drawForm(); this.changed(); } }),
          ]);
        }),
        el('div', {}, el('button', { class: 'btn btn-xs', type: 'button', text: '+ filter', onclick: () => { s.filters.push({ field: (choices.all[0] || ['plugin'])[0], op: 'eq', value: '' }); this.drawForm(); this.changed(); } })),
      ]);
    };
    put(this.form,
      field('Name', input(d.name, (v) => { d.name = v; this.changed(false); }, { placeholder: 'Report name' })),
      field('Description', input(d.description, (v) => { d.description = v || null; this.changed(false); }, { placeholder: 'Optional' })),
      el('div', { class: 'line' }, [
        field('Draw as', select(RENDERS, d.render, (v) => { d.render = v; this.drawRenderPills(); this.changed(); }, 'Draw as')),
        usesMedia ? field('Media type', select([['', 'Every media type'], ...this.types.map((t) => [t.id, t.name])], d.media_type || '', (v) => { d.media_type = v || null; this.drawForm(); this.changed(); }, 'Media type')) : null,
      ]),
      usesCalendar ? field('Calendar window', el('div', { class: 'line' }, [
        select([['next', 'Next'], ['last', 'Last']], d.time_range.kind, (v) => { d.time_range.kind = v; this.changed(); }, 'Window'),
        input(d.time_range.days, (v) => { d.time_range.days = Math.max(1, parseInt(v, 10) || 1); this.changed(); }, { type: 'number', min: '1', class: 'w-80' }),
        el('span', { class: 'muted text-sm', text: 'days' }),
      ])) : null,
      ...d.series.map(seriesBlock),
      el('div', {}, el('button', { class: 'btn btn-xs', type: 'button', text: '+ series', onclick: () => {
        const last = d.series[d.series.length - 1];
        d.series.push({ source: last ? last.source : 'library', metric: { kind: 'count' }, group_by: null, filters: [], columns: [] }); this.drawForm(); this.changed();
      } })),
    );
  }

  spec() {
    const d = this.draft;
    return {
      name: (d.name || '').trim(),
      ...(d.description ? { description: d.description } : {}),
      ...(d.media_type ? { media_type: d.media_type } : {}),
      time_range: d.time_range,
      render: d.render,
      series: d.series.map((s) => {
        const filters = s.filters.filter((c) => c.field && String(c.value).trim() !== '');
        return {
          ...(s.label ? { label: s.label } : {}),
          source: s.source,
          metric: s.metric,
          ...(s.group_by ? { group_by: s.group_by } : {}),
          ...(s.sort_by ? { sort_by: s.sort_by } : {}),
          ...(s.sort && s.sort !== 'auto' ? { sort: s.sort } : {}),
          ...(s.limit ? { limit: s.limit } : {}),
          ...(s.columns && s.columns.length ? { columns: s.columns } : {}),
          ...(filters.length ? { filters } : {}),
        };
      }),
    };
  }

  changed(rerun = true) {
    if (rerun) this.result = null;
    const dirty = !this.current || JSON.stringify(this.draft) !== this.baseline;
    const builtin = this.current && this.current.builtin;
    put(this.saveBar,
      dirty ? el('span', { class: 'muted text-sm', text: this.current ? 'Unsaved changes' : 'New report' }) : null,
      dirty || builtin ? el('button', { class: 'btn btn-primary btn-xs', type: 'button', text: builtin ? 'Save as yours…' : 'Save', onclick: () => this.save() }) : null,
      this.current && !builtin ? el('button', { class: 'btn btn-xs', type: 'button', text: 'Delete', onclick: () => this.remove() }) : null,
    );
    if (!rerun) return;
    clearTimeout(this.timer);
    this.timer = setTimeout(() => this.run(), 250);
  }

  async run() {
    const host = this.palantarr;
    // The latest run wins: an earlier one answering later draws nothing,
    // and until the latest answers there's no result to download.
    const running = (this.running || 0) + 1;
    this.running = running;
    this.result = null;
    this.preview.replaceChildren(el('div', { class: 'muted text-sm', text: 'Running…' }));
    try {
      const { result, failures } = await host.call('POST', 'run', { body: { spec: { ...this.spec(), name: this.spec().name || 'Untitled' } } });
      if (this.running !== running) return;
      this.result = result;
      this.preview.replaceChildren(
        ...[host.unanswered(failures)].filter(Boolean),
        drawResult(result),
      );
    } catch (e) {
      if (this.running !== running) return;
      this.result = null;
      this.preview.replaceChildren(host.failed("Couldn't run it", e, () => this.run()));
    }
  }

  async save() {
    const host = this.palantarr;
    let spec = this.spec();
    if (this.current && this.current.builtin) {
      const name = await host.prompt('Save as', `${spec.name} (mine)`);
      if (!name) return;
      spec = { ...spec, name: name.trim() };
    }
    if (!spec.name) { host.toast('A report needs a name', true); return; }
    const replaces = this.current && !this.current.builtin ? this.current.name : undefined;
    // Another of yours by that name is replaced only when you say so.
    const clash = spec.name !== replaces && this.saved.some((r) => r.name === spec.name);
    if (clash && !(await host.confirm(`You have a report named "${spec.name}" already. Replace it?`))) return;
    try {
      const saved = await host.call('POST', 'save', { body: { spec, ...(replaces ? { replaces } : {}), ...(clash ? { overwrite: true } : {}) } });
      host.toast(`Saved "${saved.name}"`);
      await this.reload();
      this.open(this.saved.find((r) => r.name === saved.name) || saved);
    } catch (e) {
      host.toast(`Not saved: ${e.message}`, true);
    }
  }

  async remove() {
    const host = this.palantarr;
    if (!this.current || !(await host.confirm(`Delete the report "${this.current.name}"?`))) return;
    try {
      await host.call('POST', 'delete', { body: { name: this.current.name } });
      host.toast(`Deleted "${this.current.name}"`);
      await this.reload();
      this.open(this.templates[0] || null);
    } catch (e) {
      host.toast(`Not deleted: ${e.message}`, true);
    }
  }

  async pinToHome() {
    const host = this.palantarr;
    if (!host || typeof host.pinToHome !== 'function') {
      host?.toast('Pin to Home is not supported by this host', true);
      return;
    }
    const name = (this.current && this.current.name) || (this.draft && this.draft.name || '').trim();
    if (!this.current || !name) {
      host.toast('Save this report first, then pin it to Home.', true);
      return;
    }
    const params = { report: name };
    if (this.draft && this.draft.render && this.draft.render !== this.current.render) {
      params.render = this.draft.render;
    }
    try {
      await host.pinToHome({
        plugin: 'reports',
        widget: 'report',
        title: name,
        parameters: params,
      });
    } catch (e) {
      host.toast(`Could not pin: ${(e && e.message) || e}`, true);
    }
  }

  download() {
    const host = this.palantarr;
    if (!this.result) { host.toast('Nothing to download yet', true); return; }
    host.download(`${this.spec().name || 'report'}.csv`, csv(this.result), 'text/csv')
      .catch((e) => host.toast(`Not downloaded: ${e.message || e}`, true));
  }
}

customElements.define('palantarr-reports', ReportsView);
