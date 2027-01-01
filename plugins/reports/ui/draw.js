// A report's result drawn: bars, columns, pie or donut, lines or area, a
// list, a table, stat tiles or text. For the Reports page and the Home
// widget, which load it with `palantarr.module('draw.js')`; `compact` is the
// widget's size.

export const RENDERS = [
  ['bar', 'Bar'],
  ['column', 'Column'],
  ['pie', 'Pie'],
  ['donut', 'Donut'],
  ['line', 'Line'],
  ['area', 'Area'],
  ['list', 'List'],
  ['table', 'Table'],
  ['stat', 'Stat'],
  ['plaintext', 'Text'],
];

const STYLE = `
.rd-chart text { fill: var(--fg-muted); font-size: 11px; }
.rd-chart .bar-value { fill: var(--fg-primary); }
.rd-series { margin-bottom: 14px; }
.rd-compact .rd-series { margin-bottom: 8px; }
.rd-pie { display: flex; gap: 20px; align-items: center; flex-wrap: wrap; }
.rd-compact .rd-pie { gap: 14px; }
.rd-legend { display: flex; flex-direction: column; gap: 4px; font-size: 12px; min-width: 0; flex: 1; }
.rd-legend-row { display: flex; gap: 8px; align-items: center; }
.rd-legend-dot { width: 10px; height: 10px; border-radius: 50%; flex: 0 0 10px; }
.rd-legend-val { margin-left: auto; color: var(--fg-muted); }
.rd-stats { display: grid; grid-template-columns: repeat(auto-fit, minmax(110px, 1fr)); gap: 8px; }
.rd-stat { background: var(--bg-elevated); border: 1px solid var(--border); border-radius: 8px; padding: 10px 12px; }
.rd-stat-label { font-size: 11px; color: var(--fg-muted); }
.rd-stat-val { font-size: 22px; font-weight: 700; margin-top: 2px; }
.rd-list { display: flex; flex-direction: column; gap: 4px; }
.rd-list-row { display: flex; align-items: center; justify-content: space-between; gap: 10px; padding: 8px 10px; border: 1px solid var(--border); border-radius: 7px; background: var(--bg-elevated); font-size: 12.5px; }
.rd-compact .rd-list-row { gap: 8px; padding: 6px 8px; font-size: 12px; }
.rd-list-main { display: flex; flex-direction: column; min-width: 0; gap: 2px; }
.rd-list-title { font-weight: 600; color: var(--fg-primary); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.rd-list-sub { font-size: 11.5px; color: var(--fg-muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.rd-list-val { font-weight: 600; font-size: 12px; color: var(--accent-primary); flex: 0 0 auto; }
.rd-table { overflow: auto; }
.rd-table table { width: 100%; border-collapse: collapse; font-size: 12px; }
.rd-table th, .rd-table td { padding: 4px 8px; border-bottom: 1px solid var(--border); text-align: left; }
.rd-table th { color: var(--fg-muted); font-weight: 600; font-size: 11px; }
.rd-table .num { text-align: right; }
.rd-text { margin: 0; white-space: pre-wrap; font-size: 12px; color: var(--fg-primary); }
.rd-empty, .rd-series-label { color: var(--fg-muted); font-size: 12px; padding: 6px 0; }
`;

// The page's size, and the widget's.
const SIZES = {
  full: {
    bar: { width: 560, barHeight: 24, gap: 8, labelW: 160, valueW: 54, chars: 24 },
    column: { width: 560, height: 220, padL: 42, padR: 12, padT: 18, padB: 34, colMin: 8, colMax: 46 },
    pie: { size: 200, chars: 28, centre: 16 },
    line: { width: 560, height: 220, padL: 44, padB: 24, padT: 10, padR: 10 },
  },
  compact: {
    bar: { width: 420, barHeight: 20, gap: 6, labelW: 128, valueW: 46, chars: 18 },
    column: { width: 420, height: 165, padL: 36, padR: 8, padT: 16, padB: 28, colMin: 6, colMax: 36 },
    pie: { size: 136, chars: 22, centre: 14 },
    line: { width: 420, height: 160, padL: 38, padB: 22, padT: 8, padR: 8 },
  },
};

const PALETTE = ['var(--accent-primary)', 'var(--ok)', 'var(--warn)', 'var(--err)', '#8b5cf6', '#06b6d4', 'var(--fg-muted)'];
const colour = (i) => PALETTE[i % PALETTE.length];
const truncate = (s, n) => { s = String(s ?? ''); return s.length > n ? s.slice(0, n - 1) + '…' : s; };
export const fmt = (v) => (typeof v === 'number' ? (Number.isInteger(v) ? String(v) : v.toFixed(2)) : Array.isArray(v) ? v.join(', ') : String(v ?? ''));
/** A value as text, by the kind its field declares: a size (`bytes`) by
 *  `bytes`, the host API's (`palantarr.bytes`); anything else by `fmt`. */
export const shown = (bytes) => (v, kind) => (kind === 'bytes' && typeof v === 'number' ? bytes(v) : fmt(v));
const prettyCol = (c) => String(c || '').replace(/_/g, ' ').replace(/\b\w/g, (ch) => ch.toUpperCase());
const pointLabel = (p) => p.label || '(total)';

/** A result as CSV: its rows, or each series' points. A text cell a
 *  spreadsheet would run as a formula (=, +, -, @, a tab or CR first) is
 *  written with a ' before it, so it's shown as text; a number as it is. */
export function csv(result) {
  const q = (v) => {
    const text = fmt(v);
    const safe = typeof v !== 'number' && /^[=+\-@\t\r]/.test(text) ? `'${text}` : text;
    return `"${safe.replace(/"/g, '""')}"`;
  };
  if ((result.rows || []).length && (result.columns || []).length) {
    const cols = result.columns;
    const out = [cols.map(q).join(',')];
    for (const r of result.rows) out.push(cols.map((c) => q(r[c])).join(','));
    return out.join('\n') + '\n';
  }
  const rows = [['series', 'label', 'value'].map(q).join(',')];
  for (const s of result.series || []) for (const p of s.points) rows.push([s.label, pointLabel(p), p.value].map(q).join(','));
  return rows.join('\n') + '\n';
}

/** The drawing, with the host API's `el`, `svgEl` and `injectStyle`:
 *  `draw(result, render)` draws `result` as `render` (its own when not given). */
export function drawing({ el, svgEl, injectStyle, bytes }, { compact = false } = {}) {
  injectStyle('reports-draw', STYLE);
  const show = shown(bytes);
  const text = (svg, attrs, s) => { svg.appendChild(svgEl('text', attrs)).textContent = s; };
  const size = compact ? SIZES.compact : SIZES.full;
  const empty = () => el('div', { class: 'rd-empty', text: 'No data for this report.' });

  function barChart(data) {
    if (!data.length) return empty();
    const { width, barHeight, gap, labelW, valueW, chars } = size.bar;
    const max = Math.max(...data.map((d) => d.value), 1);
    const trackW = width - labelW - valueW;
    const height = data.length * (barHeight + gap);
    const svg = svgEl('svg', { class: 'rd-chart', viewBox: `0 0 ${width} ${height}`, width: '100%', height, role: 'img' });
    data.forEach((d, i) => {
      const y = i * (barHeight + gap);
      const w = Math.max(2, Math.round((d.value / max) * trackW));
      text(svg, { x: labelW - 8, y: y + barHeight / 2 + 4, 'text-anchor': 'end' }, truncate(d.label, chars));
      svg.appendChild(svgEl('rect', { x: labelW, y, width: trackW, height: barHeight, rx: 4, fill: 'var(--bg-elevated)' }));
      svg.appendChild(svgEl('rect', { x: labelW, y, width: w, height: barHeight, rx: 4, fill: colour(i) }));
      text(svg, { class: 'bar-value', x: width - 3, y: y + barHeight / 2 + 4, 'text-anchor': 'end' }, show(d.value, d.kind));
    });
    return svg;
  }

  function columnChart(data) {
    if (!data.length) return empty();
    const { width, height, padL, padR, padT, padB, colMin, colMax } = size.column;
    const max = Math.max(...data.map((d) => d.value), 1);
    const plotW = width - padL - padR, plotH = height - padT - padB;
    const step = plotW / data.length;
    const colW = Math.max(colMin, Math.min(colMax, step * 0.65));
    const svg = svgEl('svg', { class: 'rd-chart', viewBox: `0 0 ${width} ${height}`, width: '100%', height, role: 'img' });
    svg.appendChild(svgEl('line', { x1: padL, y1: padT + plotH, x2: padL + plotW, y2: padT + plotH, stroke: 'var(--border)' }));
    text(svg, { x: padL - 5, y: padT + 8, 'text-anchor': 'end' }, show(max, data[0].kind));
    data.forEach((d, i) => {
      const h = Math.max(2, Math.round((d.value / max) * plotH));
      const cx = padL + step * i + step / 2;
      const y = padT + plotH - h;
      svg.appendChild(svgEl('rect', { x: cx - colW / 2, y, width: colW, height: h, rx: 4, fill: colour(i) }));
      text(svg, { class: 'bar-value', x: cx, y: y - 4, 'text-anchor': 'middle' }, show(d.value, d.kind));
      text(svg, { x: cx, y: height - 9, 'text-anchor': 'middle' }, truncate(d.label, Math.max(5, Math.floor(step / 6))));
    });
    return svg;
  }

  function pieChart(data, donut) {
    const rows = data.filter((d) => d.value > 0);
    if (!rows.length) return empty();
    const { size: side, chars, centre } = size.pie;
    const total = rows.reduce((s, d) => s + d.value, 0);
    const r = side / 2 - 4, cx = side / 2, cy = side / 2;
    const svg = svgEl('svg', { viewBox: `0 0 ${side} ${side}`, width: side, height: side, role: 'img' });
    let angle = -Math.PI / 2;
    rows.forEach((d, i) => {
      const frac = d.value / total;
      const end = angle + frac * 2 * Math.PI;
      const x1 = cx + r * Math.cos(angle), y1 = cy + r * Math.sin(angle);
      const x2 = cx + r * Math.cos(end), y2 = cy + r * Math.sin(end);
      svg.appendChild(frac >= 0.999
        ? svgEl('circle', { cx, cy, r, fill: colour(i) })
        : svgEl('path', { d: `M ${cx} ${cy} L ${x1} ${y1} A ${r} ${r} 0 ${frac > 0.5 ? 1 : 0} 1 ${x2} ${y2} Z`, fill: colour(i) }));
      angle = end;
    });
    if (donut) {
      svg.appendChild(svgEl('circle', { cx, cy, r: r * 0.56, fill: 'var(--bg-surface)' }));
      text(svg, { x: cx, y: cy + 5, 'text-anchor': 'middle', fill: 'var(--fg-primary)', 'font-size': String(centre), 'font-weight': '700' }, show(total, rows[0].kind));
    }
    return el('div', { class: 'rd-pie' }, [svg, el('div', { class: 'rd-legend' }, rows.map((d, i) => el('div', { class: 'rd-legend-row' }, [
      el('span', { class: 'rd-legend-dot', style: `background:${colour(i)}` }),
      el('span', { text: truncate(d.label, chars) }),
      el('span', { class: 'rd-legend-val', text: show(d.value, d.kind) }),
    ])))]);
  }

  function lineChart(series, area) {
    const lines = series.filter((s) => s.points.length);
    if (!lines.length) return empty();
    const { width, height, padL, padB, padT, padR } = size.line;
    const xs = lines[0].points.map((p) => p.label);
    const maxV = Math.max(1, ...lines.flatMap((s) => s.points.map((p) => p.value)));
    const plotW = width - padL - padR, plotH = height - padT - padB;
    const xAt = (i) => padL + (xs.length <= 1 ? plotW / 2 : (i / (xs.length - 1)) * plotW);
    const yAt = (v) => padT + plotH - (v / maxV) * plotH;
    const svg = svgEl('svg', { class: 'rd-chart', viewBox: `0 0 ${width} ${height}`, width: '100%', height, role: 'img' });
    svg.appendChild(svgEl('line', { x1: padL, y1: padT, x2: padL, y2: padT + plotH, stroke: 'var(--border)' }));
    svg.appendChild(svgEl('line', { x1: padL, y1: padT + plotH, x2: padL + plotW, y2: padT + plotH, stroke: 'var(--border)' }));
    text(svg, { x: padL - 5, y: padT + 8, 'text-anchor': 'end' }, show(maxV, lines[0].kind));
    [0, xs.length - 1].forEach((i) => text(svg, { x: xAt(i), y: height - 5, 'text-anchor': 'middle' }, truncate(xs[i], 12)));
    lines.forEach((s, li) => {
      const c = colour(li);
      const dLine = s.points.map((p, i) => `${i ? 'L' : 'M'} ${xAt(i)} ${yAt(p.value)}`).join(' ');
      if (area && s.points.length >= 2) {
        svg.appendChild(svgEl('path', { d: `${dLine} L ${xAt(s.points.length - 1)} ${padT + plotH} L ${xAt(0)} ${padT + plotH} Z`, fill: c, 'fill-opacity': '0.16' }));
      }
      svg.appendChild(svgEl('path', { d: dLine, fill: 'none', stroke: c, 'stroke-width': 2 }));
      s.points.forEach((p, i) => {
        const dot = svgEl('circle', { cx: xAt(i), cy: yAt(p.value), r: 3, fill: c });
        dot.appendChild(svgEl('title')).textContent = `${p.label}: ${show(p.value, s.kind)}`;
        svg.appendChild(dot);
      });
    });
    return svg;
  }

  // A row's value in column `c`, by its declared kind.
  const cell = (result, r, c) => show(r[c], (result.kinds || {})[c]);

  function listView(result) {
    const rows = result.rows || [];
    const cols = result.columns || [];
    if (rows.length) {
      const titleKey = cols[0] || 'title';
      const metaKey = cols.length > 2 ? cols[cols.length - 1] : cols[1];
      const subKeys = cols.slice(1).filter((k) => k !== metaKey);
      return el('div', { class: 'rd-list' }, rows.map((r) => {
        const primary = fmt(r[titleKey] ?? r.title ?? r.name ?? '(item)');
        const subParts = subKeys.map((k) => cell(result, r, k)).filter(Boolean);
        const subText = subParts.length ? subParts.join(' · ') : (r.subtitle ? String(r.subtitle) : '');
        const rightVal = metaKey && metaKey !== titleKey && r[metaKey] != null ? cell(result, r, metaKey) : '';
        return el('div', { class: 'rd-list-row' }, [
          el('div', { class: 'rd-list-main' }, [
            el('span', { class: 'rd-list-title', text: primary }),
            subText ? el('span', { class: 'rd-list-sub', text: subText }) : null,
          ]),
          rightVal ? el('span', { class: 'rd-list-val', text: rightVal }) : null,
        ]);
      }));
    }
    const s = (result.series || [])[0];
    if (!s || !s.points.length) return empty();
    return el('div', { class: 'rd-list' }, s.points.map((p) => el('div', { class: 'rd-list-row' }, [
      el('span', { class: 'rd-list-title', text: pointLabel(p) }),
      el('span', { class: 'rd-list-val', text: show(p.value, s.kind) }),
    ])));
  }

  function tableView(result) {
    const rows = result.rows || [];
    const cols = result.columns || [];
    if (rows.length && cols.length) {
      return el('div', { class: 'rd-table' }, el('table', {}, [
        el('thead', {}, el('tr', {}, cols.map((c) => el('th', { text: prettyCol(c) })))),
        el('tbody', {}, rows.map((r) => el('tr', {}, cols.map((c) => el('td', { text: cell(result, r, c) }))))),
      ]));
    }
    const series = result.series || [];
    const labels = [];
    series.forEach((s) => s.points.forEach((p) => { if (!labels.includes(p.label)) labels.push(p.label); }));
    return el('div', { class: 'rd-table' }, el('table', {}, [
      el('thead', {}, el('tr', {}, [el('th', { text: '' }), ...series.map((s) => el('th', { class: 'num', text: s.label }))])),
      el('tbody', {}, labels.map((l) => el('tr', {}, [el('td', { text: l || '(total)' }), ...series.map((s) => {
        const p = s.points.find((x) => x.label === l);
        return el('td', { class: 'num', text: p ? show(p.value, s.kind) : '' });
      })]))),
    ]));
  }

  const stat = (label, value) => el('div', { class: 'rd-stat' }, [
    el('div', { class: 'rd-stat-label', text: label }),
    el('div', { class: 'rd-stat-val', text: value }),
  ]);
  const points = (s) => s.points.map((p) => ({ label: pointLabel(p), value: p.value, kind: s.kind }));
  const eachSeries = (series, chart) => el('div', {}, series.map((s) => el('div', { class: 'rd-series' }, [
    series.length > 1 ? el('div', { class: 'rd-series-label', text: s.label }) : null,
    chart(points(s)),
  ])));

  function draw(result, render) {
    const series = (result && result.series) || [];
    const hasRows = ((result && result.rows) || []).length > 0;
    if (!hasRows && (!series.length || series.every((s) => !s.points.length))) return empty();
    const kind = render || result.render || 'bar';
    let drawn;
    switch (kind) {
      case 'stat':
        drawn = el('div', { class: 'rd-stats' }, hasRows
          ? stat((series[0] && series[0].label) || result.name || 'Items', String(result.rows.length))
          : series.map((s) => stat(s.label, show(s.points.reduce((t, p) => t + p.value, 0), s.kind))));
        break;
      case 'pie':
      case 'donut':
        drawn = pieChart(points(series[0]), kind === 'donut');
        break;
      case 'column':
        drawn = eachSeries(series, columnChart);
        break;
      case 'line':
      case 'area':
        drawn = lineChart(series, kind === 'area');
        break;
      case 'list':
        drawn = listView(result);
        break;
      case 'table':
        drawn = tableView(result);
        break;
      case 'plaintext': {
        const cols = result.columns || [];
        drawn = el('pre', {
          class: 'rd-text',
          text: hasRows && cols.length
            ? result.rows.map((r) => cols.map((c) => `${prettyCol(c)}: ${cell(result, r, c)}`).join(' | ')).join('\n')
            : series.map((s) => `${s.label}\n` + s.points.map((p) => `  ${pointLabel(p)}: ${show(p.value, s.kind)}`).join('\n')).join('\n\n'),
        });
        break;
      }
      default:
        drawn = eachSeries(series, barChart);
    }
    return el('div', { class: compact ? 'rd-compact' : null }, drawn);
  }

  return draw;
}
