// Home widget component for running a named report (built-in, plugin, or user-saved)
// inside a Home dashboard grid cell with full output-type selection (bar, column,
// pie, donut, line, area, list, table, stat, text) and inline chart switcher.

const STYLE = `
palantarr-report-widget { display: flex; flex-direction: column; height: 100%; min-height: 0; gap: 8px; }
palantarr-report-widget .rw-head { display: flex; align-items: center; justify-content: space-between; gap: 6px; }
palantarr-report-widget .rw-title { font-weight: 600; font-size: 13px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
palantarr-report-widget .rw-tools { display: flex; align-items: center; gap: 6px; flex: 0 0 auto; }
palantarr-report-widget .rw-select { font-size: 11px; padding: 2px 6px; border-radius: 5px; border: 1px solid var(--border); background: var(--bg-elevated); color: var(--fg-muted); font-family: inherit; cursor: pointer; }
palantarr-report-widget .rw-select:hover { color: var(--fg-primary); border-color: var(--accent-primary); }
palantarr-report-widget .rw-link { font-size: 11px; color: var(--accent-primary); text-decoration: none; cursor: pointer; flex: 0 0 auto; background: none; border: 0; padding: 0; font-family: inherit; }
palantarr-report-widget .rw-link:hover { text-decoration: underline; }
palantarr-report-widget .rw-body { flex: 1 1 auto; min-height: 0; overflow: auto; }
palantarr-report-widget .rw-empty { color: var(--fg-muted); font-size: 12px; padding: 6px 0; }
palantarr-report-widget .rw-err { color: var(--err); font-size: 12px; }
`;

// The host API's element helper (palantarr.el), set as a screen connects.
let el;
// The drawing (draw.js), loaded as a screen connects.
let RENDERS, drawResult;

function parseDays(range) {
  const m = String(range || '').trim().match(/^(\d+)d$/);
  return m ? Math.min(365, Math.max(1, parseInt(m[1], 10))) : null;
}

class ReportWidget extends HTMLElement {
  async connectedCallback() {
    el = this.palantarr.el;
    const draw = await this.palantarr.module('draw.js');
    RENDERS = draw.RENDERS;
    drawResult = draw.drawing(this.palantarr, { compact: true });
    const host = this.palantarr;
    host.injectStyle('reports-widget', STYLE);
    const params = (host && host.params) || {};
    const wanted = (params.report || '').trim();
    let currentRender = (params.render || '').trim();
    const limit = Number(params.limit) > 0 ? Math.min(250, Math.round(Number(params.limit))) : null;

    const body = el('div', { class: 'rw-body' }, el('div', { class: 'rw-empty', text: 'Loading…' }));
    const openReports = (name) => {
      const q = new URLSearchParams({ plugin: 'reports', id: 'reports', ...(name ? { report: name } : {}) });
      host.navigate(`#view?${q}`);
    };
    const tools = el('div', { class: 'rw-tools' });
    const head = el('div', { class: 'rw-head' }, [
      el('span', { class: 'rw-title', text: wanted || 'Report' }),
      tools,
    ]);
    tools.append(el('button', { class: 'rw-link', type: 'button', text: 'Reports ↗', onclick: () => openReports(wanted) }));
    this.replaceChildren(head, body);

    try {
      const all = await host.call('GET', 'reports');
      const candidates = [...(all.saved || []), ...(all.templates || []), ...(all.plugin_reports || [])];
      if (!wanted) {
        if (!candidates.length) {
          body.replaceChildren(el('div', { class: 'rw-empty', text: 'No reports available yet.' }));
          return;
        }
        body.replaceChildren(el('div', { class: 'rw-empty', text: 'Edit Home and configure this widget (⚙) to pick a report & chart type, or click "Pin to Home" in Reports.' }));
        return;
      }
      const spec = candidates.find((r) => r.name === wanted);
      if (!spec) {
        body.replaceChildren(el('div', { class: 'rw-empty', text: `Report "${wanted}" not found.` }));
        return;
      }
      const runSpec = JSON.parse(JSON.stringify(spec));
      if (currentRender) runSpec.render = currentRender;
      if (limit) {
        (runSpec.series || []).forEach((s) => { s.limit = limit; });
      }
      const days = parseDays(params.time_range);
      if (days && (runSpec.series || []).some((s) => s.source === 'calendar')) {
        runSpec.time_range = { kind: 'next', days };
      }
      const res = await host.call('POST', 'run', { body: { spec: runSpec } });
      if (res && res.result) {
        const active = currentRender || res.result.render || 'bar';
        const switcher = el('select', {
          class: 'rw-select',
          'aria-label': 'Chart or view type',
          title: 'Switch chart / view type',
          onchange: () => {
            currentRender = switcher.value;
            body.replaceChildren(drawResult(res.result, currentRender));
          },
        }, RENDERS.map(([v, lbl]) => el('option', { value: v, text: lbl, ...(v === active ? { selected: '' } : {}) })));
        tools.prepend(switcher);
        body.replaceChildren(drawResult(res.result, active));
      } else {
        body.replaceChildren(el('div', { class: 'rw-err', text: `"${wanted}" answered no result.` }));
      }
    } catch (e) {
      body.replaceChildren(el('div', { class: 'rw-err', text: String((e && e.message) || e) }));
    }
  }
}

if (!customElements.get('palantarr-report-widget')) {
  customElements.define('palantarr-report-widget', ReportWidget);
}
