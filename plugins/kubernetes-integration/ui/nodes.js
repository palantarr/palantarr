// Cluster status Home widget: live node cards with sparklines and filesystem bars.
// Runs in a sandboxed iframe (no direct network access); all data arrives through
// `this.palantarr.call('GET', 'nodes')`.

const STYLE = `
:host, palantarr-k8s-nodes { display: block; color: var(--fg-primary); font-family: inherit; }
.k8s-wrap { display: flex; flex-direction: column; gap: 10px; }
.k8s-topbar { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.k8s-title { display: flex; align-items: center; gap: 8px; font-size: 13px; font-weight: 600; color: var(--fg-primary); }
.k8s-pills { display: flex; gap: 6px; flex-wrap: wrap; }
.k8s-pill { font-size: 10px; font-weight: 700; letter-spacing: 0.06em; text-transform: uppercase; padding: 2px 7px; border-radius: 4px; background: var(--bg-elevated); border: 1px solid var(--border); color: var(--fg-muted); }
.k8s-actions { display: flex; align-items: center; gap: 8px; font-size: 11px; color: var(--fg-muted); }
.k8s-btn { font: inherit; font-size: 11px; padding: 3px 9px; border-radius: 5px; border: 1px solid var(--border); background: var(--bg-surface); color: var(--fg-primary); cursor: pointer; }
.k8s-btn:hover { background: var(--hover, var(--bg-elevated)); }
.k8s-grid { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 10px; }
@media (max-width: 1020px) { .k8s-grid { grid-template-columns: repeat(2, minmax(0, 1fr)); } }
@media (max-width: 660px) { .k8s-grid { grid-template-columns: 1fr; } }
.k8s-card { background: var(--bg-surface); border: 1px solid var(--border); border-radius: var(--radius-md, 8px); padding: 11px 12px; display: flex; flex-direction: column; gap: 10px; }
.k8s-card.not-ready { border-color: color-mix(in srgb, var(--err) 55%, var(--border)); }
.k8s-head { display: flex; align-items: flex-start; gap: 9px; }
.k8s-rack { width: 24px; height: 24px; flex: 0 0 auto; color: var(--fg-muted); margin-top: 1px; }
.k8s-ident { min-width: 0; flex: 1; }
.k8s-name-row { display: flex; align-items: center; gap: 6px; }
.k8s-name { font-weight: 600; font-size: 13px; color: var(--fg-primary); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.k8s-dot { width: 7px; height: 7px; border-radius: 50%; flex: 0 0 auto; background: var(--ok); }
.k8s-dot.bad { background: var(--err); }
.k8s-spec { font-size: 11px; color: var(--fg-muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; margin-top: 1px; }
.k8s-cluster { flex: 0 0 auto; font-size: 9px; font-weight: 700; letter-spacing: 0.08em; text-transform: uppercase; padding: 2px 6px; border-radius: 4px; background: var(--bg-elevated); border: 1px solid var(--border); color: var(--fg-muted); }
.k8s-metrics { display: grid; gap: 6px; }
.k8s-metric { display: flex; flex-direction: column; align-items: center; gap: 3px; min-width: 0; }
.k8s-m-label { font-size: 10px; letter-spacing: 0.06em; text-transform: uppercase; color: var(--fg-muted); font-weight: 600; }
.k8s-spark { width: 100%; height: 34px; border-radius: 4px; background: color-mix(in srgb, var(--bg-canvas, #0d1117) 55%, var(--bg-elevated)); overflow: hidden; display: block; }
.k8s-m-val { font-size: 11px; font-variant-numeric: tabular-nums; color: var(--fg-primary); font-weight: 500; white-space: nowrap; }
.k8s-disks { display: flex; flex-direction: column; gap: 5px; }
.k8s-disk { position: relative; height: 21px; border-radius: 4px; background: var(--bg-elevated); overflow: hidden; display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 0 7px; font-size: 11px; }
.k8s-disk-fill { position: absolute; inset: 0 auto 0 0; background: color-mix(in srgb, var(--accent-primary) 52%, transparent); border-radius: 4px; transition: width 0.25s ease; }
.k8s-disk-fill.warn { background: color-mix(in srgb, var(--warn) 55%, transparent); }
.k8s-disk-fill.crit { background: color-mix(in srgb, var(--err) 58%, transparent); }
.k8s-disk-left, .k8s-disk-right { position: relative; z-index: 1; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.k8s-disk-left { display: flex; align-items: center; gap: 6px; min-width: 0; }
.k8s-dev { font-weight: 600; color: var(--fg-primary); }
.k8s-mnt { color: var(--fg-muted); overflow: hidden; text-overflow: ellipsis; }
.k8s-disk-right { flex: 0 0 auto; font-variant-numeric: tabular-nums; color: var(--fg-primary); font-size: 10.5px; }
.k8s-notice { padding: 8px 10px; border-radius: 6px; border: 1px solid var(--border); background: var(--bg-elevated); color: var(--fg-muted); font-size: 12px; }
`;

// The host API's element helpers and byte size (palantarr.el, .svgEl,
// .bytes), set as a screen connects.
let el;
let svgEl;
let bytes;

function rackIcon() {
  const svg = svgEl('svg', { class: 'k8s-rack', viewBox: '0 0 24 24', fill: 'none', 'aria-hidden': 'true' });
  [3, 10, 17].forEach((y) => {
    svg.appendChild(svgEl('rect', { x: 2.5, y, width: 19, height: 4.5, rx: 1, fill: 'currentColor', opacity: '0.28', stroke: 'currentColor', 'stroke-width': '1.2' }));
    svg.appendChild(svgEl('circle', { cx: 5.5, cy: y + 2.25, r: 0.9, fill: 'currentColor' }));
    svg.appendChild(svgEl('circle', { cx: 8.3, cy: y + 2.25, r: 0.9, fill: 'currentColor', opacity: '0.6' }));
  });
  return svg;
}

function formatNet(kbs) {
  if (kbs == null || !Number.isFinite(kbs)) return '—';
  if (kbs >= 1024) return `${(kbs / 1024).toFixed(1)} MB/s`;
  return `${Math.round(kbs)} kB/s`;
}

function sparkline(points, { min = 0, max = 100, autoMax = false } = {}) {
  const w = 100, h = 34, padT = 3, padB = 2;
  const svg = svgEl('svg', { class: 'k8s-spark', viewBox: `0 0 ${w} ${h}`, preserveAspectRatio: 'none', role: 'img' });
  const vals = (points || []).filter((v) => typeof v === 'number' && Number.isFinite(v));
  if (!vals.length) return svg;
  const hi = autoMax ? Math.max(max, ...vals, 1) : Math.max(max, ...vals);
  const lo = Math.min(min, ...vals);
  const span = Math.max(hi - lo, 1e-6);
  const series = vals.length === 1 ? [vals[0], vals[0]] : vals;
  const coords = series.map((v, i) => {
    const x = (i / (series.length - 1)) * w;
    const y = padT + (h - padT - padB) * (1 - (v - lo) / span);
    return [Number(x.toFixed(2)), Number(y.toFixed(2))];
  });
  const line = coords.map(([x, y], i) => `${i ? 'L' : 'M'}${x} ${y}`).join(' ');
  const area = `${line} L${w} ${h} L0 ${h} Z`;
  svg.appendChild(svgEl('path', { d: area, fill: 'var(--accent-primary)', opacity: '0.20' }));
  svg.appendChild(svgEl('path', { d: line, fill: 'none', stroke: 'var(--accent-primary)', 'stroke-width': '1.5', 'vector-effect': 'non-scaling-stroke' }));
  return svg;
}

function metricTile(label, valueText, history, opts) {
  return el('div', { class: 'k8s-metric' }, [
    el('div', { class: 'k8s-m-label', text: label }),
    sparkline(history, opts),
    el('div', { class: 'k8s-m-val', text: valueText }),
  ]);
}

function diskRow(d) {
  const pct = Math.max(0, Math.min(100, Math.round(d.pct || 0)));
  const tone = pct >= 92 ? ' crit' : pct >= 80 ? ' warn' : '';
  return el('div', { class: 'k8s-disk', title: `${d.device} mounted on ${d.mount}` }, [
    el('div', { class: `k8s-disk-fill${tone}`, style: `width:${pct}%` }),
    el('div', { class: 'k8s-disk-left' }, [
      el('span', { class: 'k8s-dev', text: d.device || 'disk' }),
      d.mount ? el('span', { class: 'k8s-mnt', text: d.mount }) : null,
    ]),
    el('div', { class: 'k8s-disk-right', text: `${pct}% (${bytes(d.used_bytes) || '0 B'} / ${bytes(d.total_bytes) || '0 B'})` }),
  ]);
}

function nodeCard(n) {
  const hist = n.history || {};
  const tiles = [
    metricTile('CPU', n.cpu_pct != null ? `${Math.round(n.cpu_pct)}%` : '—', hist.cpu && hist.cpu.length ? hist.cpu : (n.cpu_pct != null ? [n.cpu_pct] : []), { min: 0, max: 100 }),
    metricTile('MEM', n.mem_pct != null ? `${Math.round(n.mem_pct)}%` : '—', hist.mem && hist.mem.length ? hist.mem : (n.mem_pct != null ? [n.mem_pct] : []), { min: 0, max: 100 }),
  ];
  if (n.net_kbs != null || (hist.net && hist.net.length)) {
    tiles.push(metricTile('NET', formatNet(n.net_kbs), hist.net || [n.net_kbs || 0], { min: 0, max: 100, autoMax: true }));
  }
  if (n.gpu_pct != null || (hist.gpu && hist.gpu.length)) {
    tiles.push(metricTile('GPU', n.gpu_pct != null ? `${Math.round(n.gpu_pct)}%` : '0%', hist.gpu || [n.gpu_pct || 0], { min: 0, max: 100 }));
  }
  if (n.temp_c != null || (hist.temp && hist.temp.length)) {
    tiles.push(metricTile('TEMP', n.temp_c != null ? `${Math.round(n.temp_c)} °C` : '—', hist.temp || [n.temp_c || 0], { min: 20, max: 85, autoMax: true }));
  }
  const metricsRow = el('div', { class: 'k8s-metrics', style: `grid-template-columns: repeat(${tiles.length}, minmax(0, 1fr))` }, tiles);
  const disks = (n.disks || []).length ? el('div', { class: 'k8s-disks' }, n.disks.map(diskRow)) : null;

  return el('div', { class: 'k8s-card' + (n.ready ? '' : ' not-ready') }, [
    el('div', { class: 'k8s-head' }, [
      rackIcon(),
      el('div', { class: 'k8s-ident' }, [
        el('div', { class: 'k8s-name-row' }, [
          el('span', { class: 'k8s-name', text: n.name }),
          !n.ready ? el('span', { class: 'k8s-dot bad', title: 'Node NotReady' }) : null,
        ]),
        el('div', { class: 'k8s-spec', text: n.spec || n.arch || '' }),
      ]),
      el('span', { class: 'k8s-cluster', text: n.cluster || 'CLUSTER' }),
    ]),
    metricsRow,
    disks,
  ]);
}

class K8sNodesWidget extends HTMLElement {
  connectedCallback() {
    el = this.palantarr.el;
    svgEl = this.palantarr.svgEl;
    bytes = this.palantarr.bytes;
    if (!this.shadowRoot) {
      this.attachShadow({ mode: 'open' });
    }
    this.styleEl = el('style', { text: STYLE });
    this.root = el('div', { class: 'k8s-wrap' });
    this.shadowRoot.replaceChildren(this.styleEl, this.root);
    this.load();
    // Not while the tab is hidden.
    this.timer = setInterval(() => document.hidden || this.load(true), 15000);
  }

  disconnectedCallback() {
    if (this.timer) clearInterval(this.timer);
  }

  async load(silent = false) {
    if (!silent) {
      this.root.replaceChildren(el('div', { class: 'k8s-notice', text: 'Loading cluster status…' }));
    }
    try {
      const data = await this.palantarr.call('GET', 'nodes');
      this.render(data);
    } catch (err) {
      this.root.replaceChildren(
        el('div', { class: 'k8s-topbar' }, [el('div', { class: 'k8s-title', text: 'Status' })]),
        this.palantarr.failed("Couldn't load cluster status", err, () => this.load()),
      );
    }
  }

  render(data) {
    const nodes = data.nodes || [];
    const warnings = data.warnings || [];
    const clusters = data.clusters || [];
    const stamp = new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' });

    const top = el('div', { class: 'k8s-topbar' }, [
      el('div', { class: 'k8s-title' }, [
        el('span', { text: 'Status' }),
        clusters.length ? el('div', { class: 'k8s-pills' }, clusters.map((c) => el('span', { class: 'k8s-pill', text: c }))) : null,
      ]),
      el('div', { class: 'k8s-actions' }, [
        el('span', { text: `${nodes.length} node${nodes.length === 1 ? '' : 's'} · ${stamp}` }),
        el('button', { class: 'k8s-btn', type: 'button', text: 'Refresh', onclick: () => this.load(true) }),
      ]),
    ]);

    const body = nodes.length
      ? el('div', { class: 'k8s-grid' }, nodes.map(nodeCard))
      : el('div', { class: 'k8s-notice', text: 'No Kubernetes nodes found. Configure in-cluster RBAC, an API URL + token, or a read-only kubeconfig in Plugins → Kubernetes.' });

    this.root.replaceChildren(
      top,
      ...warnings.map((w) => el('div', { class: 'k8s-notice', text: w })),
      body,
    );
  }
}

customElements.define('palantarr-k8s-nodes', K8sNodesWidget);
