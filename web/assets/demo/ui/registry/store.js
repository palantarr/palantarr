// The registry plugin's view: the app's Plugins page. A card for every
// plugin installed here (first, with its state and what it provides) and for
// everything the registries list, filtered by what it's for, what it can
// do, state, kind, status and media type. Installing is one click through the server's installer, or by
// instructions (the chart, or compose): a plugin appears once it registers.
//
// Its route: #plugins, or #view?plugin=registry&id=store&open=<plugin id>.

const KINDS = { integration: 'Integration', native: 'Native', demo: 'Demo' };
// How far each is proven (docs/PROJECT_STATUS.md), or not yet released.
const STATUSES = {
  'in-use': 'In use', 'tested-upstream': 'Tested upstream', 'tested-deployed': 'Tested deployed',
  prototype: 'Prototype', planned: 'Planned', deprecated: 'Deprecated',
};
const STATES = { running: 'Running', not_heard: 'Not heard from', not_installed: 'Not installed' };
// The State filter: what each choice keeps.
const STATE_FILTERS = {
  running: (l) => l.state === 'running',
  stopped: (l) => l.state === 'not_heard',
  update: (l) => !!l.update,
  off: (l) => !!(l.installed && l.installed.off),
  not_installed: (l) => l.state === 'not_installed',
};

// How long a newly installed plugin is waited for, to open its settings.
const REGISTER_WAIT_MS = 120000;
const REGISTER_POLL_MS = 2000;

// Icon-only buttons: a cog (settings), an up-arrow (update) and a bin (uninstall).
const ICONS = {
  settings: '<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06A1.65 1.65 0 0 0 4.68 15a1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06A1.65 1.65 0 0 0 9 4.68a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06A1.65 1.65 0 0 0 19.4 9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/></svg>',
  update: '<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 19V5M5 12l7-7 7 7"/></svg>',
  remove: '<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M3 6h18M8 6V4h8v2M6 6l1 14h10l1-14M10 11v6M14 11v6"/></svg>',
};
function iconButton(kind, label, onclick) {
  const b = el('button', { class: `btn store-act store-${kind}`, type: 'button', 'aria-label': label, title: label, onclick });
  b.innerHTML = ICONS[kind];
  return b;
}

const STYLE = `
palantarr-store .store-grid { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 12px; }
@media (max-width: 1100px) { palantarr-store .store-grid { grid-template-columns: repeat(2, minmax(0, 1fr)); } }
@media (max-width: 640px) { palantarr-store .store-grid { grid-template-columns: minmax(0, 1fr); } }
palantarr-store .store-group { margin-bottom: 18px; }
palantarr-store .store-group > summary { cursor: pointer; font-weight: 600; margin-bottom: 10px; }
palantarr-store .store-card { display: flex; flex-direction: column; gap: 8px; padding: 14px 16px; border: 1px solid var(--border);
  border-radius: var(--radius-md); background: var(--bg-surface); min-width: 0; }
palantarr-store .store-card.is-open { grid-column: 1 / -1; }
palantarr-store .store-head { display: flex; align-items: center; gap: 10px; }
palantarr-store .store-icon { width: 32px; height: 32px; flex: 0 0 32px; border-radius: 8px; background: var(--bg-elevated); padding: 5px; box-sizing: border-box; }
palantarr-store .store-name { font-weight: 600; }
palantarr-store .store-sub { font-size: 12px; color: var(--fg-muted); }
palantarr-store .store-desc { font-size: 13px; color: var(--fg-muted); flex: 1; }
palantarr-store .store-tags { display: flex; flex-wrap: wrap; gap: 4px; }
palantarr-store .store-uses { display: flex; flex-wrap: wrap; gap: 4px; }
palantarr-store .store-badges { display: flex; flex-wrap: wrap; gap: 4px; }
palantarr-store .store-badges .pill { white-space: nowrap; }
palantarr-store .store-use { font-size: 12px; font-weight: 600; padding: 2px 8px; border-radius: 999px;
  color: var(--accent-primary); background: color-mix(in srgb, var(--accent-primary) 14%, transparent); }
palantarr-store .store-foot { display: flex; align-items: center; gap: 10px; font-size: 12px; }
palantarr-store .store-foot a { color: var(--fg-muted); }
palantarr-store .store-foot .store-actions { margin-left: auto; display: flex; gap: 6px; }
palantarr-store .store-act { padding: 5px 7px; line-height: 0; }
palantarr-store .store-update { color: var(--ok); border-color: color-mix(in srgb, var(--ok) 45%, var(--border)); }
palantarr-store .store-remove { color: var(--err); border-color: color-mix(in srgb, var(--err) 45%, var(--border)); }
palantarr-store .store-how h4 { margin: 10px 0 4px; font-size: 12px; }
palantarr-store .store-how pre { margin: 0; padding: 10px 12px; border-radius: 7px; background: var(--bg-elevated); font-size: 12px; overflow-x: auto; white-space: pre; }
palantarr-store .store-sources { margin-top: 20px; display: flex; flex-direction: column; gap: 6px; }
palantarr-store .store-sources h3 { margin: 0 0 4px; font-size: 13px; }
palantarr-store .store-source { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; font-size: 12px; color: var(--fg-muted); }
palantarr-store .store-source code { color: var(--fg-primary); overflow-wrap: anywhere; }
palantarr-store .store-chips { display: flex; flex-wrap: wrap; gap: 4px; padding: 0; border: 0; background: none; color: inherit; font: inherit; text-align: left; cursor: pointer; }
palantarr-store .store-chips .tag { display: inline-flex; align-items: center; }
palantarr-store .store-details { display: grid; grid-template-columns: max-content 1fr; gap: 2px 10px; font-size: 12px; color: var(--fg-muted); margin: 0; }
palantarr-store .store-details dt { font-weight: 600; color: var(--fg-primary); }
palantarr-store .store-details dd { margin: 0; }
palantarr-store .store-dot { display: inline-block; width: 7px; height: 7px; border-radius: 50%; background: var(--accent-primary); margin-right: 4px; }
palantarr-store .store-card.is-off { opacity: 0.75; }
palantarr-store .store-link-btn { padding: 0; border: 0; background: none; color: var(--accent-primary); font: inherit; cursor: pointer; text-decoration: underline; text-underline-offset: 2px; }
palantarr-store .store-shots { display: grid; grid-template-columns: repeat(auto-fill, minmax(280px, 1fr)); gap: 12px; margin-top: 4px; }
palantarr-store .store-shot { margin: 0; border: 1px solid var(--border); border-radius: var(--radius-md); background: var(--bg-elevated); overflow: hidden; display: flex; flex-direction: column; }
palantarr-store .store-shot-btn { padding: 0; border: 0; background: var(--bg-canvas); cursor: zoom-in; display: block; width: 100%; }
palantarr-store .store-shot img { width: 100%; height: 180px; object-fit: contain; display: block; border-bottom: 1px solid var(--border); }
palantarr-store .store-shot figcaption { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 8px 10px; font-size: 12px; color: var(--fg-muted); }
palantarr-store .store-lightbox { position: fixed; inset: 0; z-index: 100; background: rgba(0, 0, 0, 0.82); display: flex; align-items: center; justify-content: center; padding: 24px; }
palantarr-store .store-lightbox-box { display: flex; flex-direction: column; gap: 10px; max-width: 92vw; max-height: 92vh; }
palantarr-store .store-lightbox-head { display: flex; align-items: center; justify-content: space-between; gap: 12px; color: #fff; font-size: 13px; }
palantarr-store .store-lightbox img { max-width: 92vw; max-height: 82vh; object-fit: contain; border-radius: var(--radius-md); border: 1px solid var(--border); background: var(--bg-canvas); }
`;

// The host API's element helper and labels (palantarr.el,
// .permissionLabel, .installLabel), set as a screen connects.
let el;
let permissionLabel;
let installLabel;

function select(label, options, value, onchange) {
  return el('select', { class: 'view-select', 'aria-label': label, onchange: (e) => onchange(e.target.value) },
    [el('option', { value: '', text: label }), ...options.map(([v, t]) => el('option', { value: v, text: t, ...(v === value ? { selected: '' } : {}) }))]);
}

// How to install or update a listing by hand (install.js), loaded as a
// screen connects.
let instructions;

// A listing whose upstream usually runs locally, under the chart's network
// policies.
const LOCAL_NOTE = "Its upstream usually runs on your network or in the cluster: with the chart's network policies, give its address in networkPolicy.upstreams.";

class StoreView extends HTMLElement {
  async connectedCallback() {
    el = this.palantarr.el;
    ({ permissionLabel, installLabel } = this.palantarr);
    this.host = this.palantarr;
    this.busy = new Map();
    this.state = { q: '', use: '', cap: (this.host.params || {}).capability || '', state: '', kind: '', status: '', type: '', open: (this.host.params || {}).open ? `${this.host.params.open}:details` : '', closed: {} };
    this.replaceChildren(el('style', { text: STYLE }), el('div', { class: 'loading', text: 'Reading the registries…' }));
    await this.load(false);
  }

  async load(refresh) {
    try {
      ({ instructions } = await this.host.module('install.js'));
      this.data = await this.host.call('GET', 'listings', refresh ? { query: { refresh: '1' } } : {});
    } catch (e) {
      this.replaceChildren(el('style', { text: STYLE }), this.host.failed("Couldn't read the registries", e, () => this.load(refresh)));
      return;
    }
    this.render();
  }

  render() {
    const { listings = [], registries = [], uses = [], capabilities = {} } = this.data;
    const s = this.state;
    const types = [...new Set(listings.flatMap((l) => l.media_types || []))].sort();
    // Only the uses something listed has.
    const had = new Set(listings.flatMap((l) => l.uses || []));
    const useChoices = uses.filter((u) => had.has(u.id)).map((u) => [u.id, u.label]);
    // One asked for by a link stays chosen though nothing listed offers it.
    const named = s.cap && !capabilities[s.cap] ? { ...capabilities, [s.cap]: s.cap } : capabilities;
    const capChoices = Object.entries(named).sort((a, b) => a[1].localeCompare(b[1]));

    const set = (k) => (v) => { this.state[k] = v; this.render(); };
    const search = el('input', { class: 'field-input', type: 'search', placeholder: 'Find a plugin…', value: s.q, 'aria-label': 'Find a plugin',
      oninput: (e) => { this.state.q = e.target.value; this.renderGrid(grid, e.target); } });
    const toolbar = el('div', { class: 'dt-toolbar flex gap-8 flex-wrap items-center mb-14' }, [
      search,
      select('Any use', useChoices, s.use, set('use')),
      select('Any capability', capChoices, s.cap, set('cap')),
      select('Any state', [['running', 'Running'], ['off', 'Off'], ['stopped', 'Installed, not running'], ['update', 'Update available'], ['not_installed', 'Not installed']], s.state, set('state')),
      select('Any kind', Object.entries(KINDS), s.kind, set('kind')),
      select('Any status', Object.entries(STATUSES), s.status, set('status')),
      select('Any media type', types.map((t) => [t, t]), s.type, set('type')),
      el('button', { class: 'btn', type: 'button', text: 'Refresh', onclick: () => this.load(true) }),
      el('button', { class: 'btn', type: 'button', text: 'Manage sources', onclick: () => this.manageSources() }),
    ]);
    const grid = el('div', { class: 'store-groups' });
    this.renderGrid(grid);

    const failed = registries.filter((r) => r.error);
    this.replaceChildren(
      el('style', { text: STYLE }),
      toolbar,
      // The installer's status unread isn't no installer: said, with a Retry.
      ...(this.data.host_error ? [this.host.failed("Couldn't read the server's installer", this.data.host_error, () => this.load(false))] : []),
      ...failed.map((r) => el('div', { class: 'callout warn mb-12' }, [el('strong', { text: `Couldn't read ${r.url}: ` }), r.error])),
      ...registries.filter((r) => r.note).map((r) => el('div', { class: 'callout mb-12', text: r.note })),
      grid,
      this.sources(registries),
    );
  }

  renderGrid(grid, focus) {
    const s = this.state;
    const needle = s.q.toLowerCase();
    const list = (this.data.listings || []).filter((l) => (!s.state || STATE_FILTERS[s.state](l))
      && (!s.use || (l.uses || []).includes(s.use))
      && (!s.cap || (l.offers || []).includes(s.cap))
      && (!s.kind || l.kind === s.kind) && (!s.status || l.status === s.status)
      && (!s.type || (l.media_types || []).includes(s.type))
      && (!needle || `${l.name} ${l.description} ${l.id} ${this.useLabels(l).join(' ')}`.toLowerCase().includes(needle)));
    // Under a heading for each use, in the order the page is sent them;
    // a plugin that says none is under Other.
    const groups = [...(this.data.uses || []), { id: undefined, label: 'Other' }]
      .map((u) => ({ label: u.label, items: list.filter((l) => l.group === u.id) }))
      .filter((g) => g.items.length);
    grid.replaceChildren(...(groups.length
      ? groups.map((g) => el('details', {
        class: 'store-group',
        ...(s.closed[g.label] ? {} : { open: '' }),
        ontoggle: (e) => { s.closed[g.label] = !e.target.open; },
      }, [
        el('summary', { text: `${g.label} (${g.items.length})` }),
        el('div', { class: 'store-grid' }, g.items.map((l) => this.card(l, grid))),
      ]))
      : [el('div', { class: 'empty-state' }, [el('h3', { text: s.cap && !(this.data.capabilities || {})[s.cap] ? `No source lists a plugin offering ${s.cap}` : 'No plugins match' })])]));
    if (focus) focus.focus();
  }

  /** Where the listings come from: each source, read or not, how many
   *  plugins it lists and who signs them. */
  sources(registries) {
    const signer = (r) => (r.signer ? `signed by ${r.signer.identity || r.signer.issuer}` : 'no signer');
    return el('div', { class: 'store-sources' }, [
      el('h3', { text: 'Sources' }),
      ...(registries.length ? registries.map((r) => el('div', { class: 'store-source' }, [
        el('span', { class: 'pill' + (r.error ? ' warn' : ' ok'), text: r.error ? "Couldn't read" : `${r.plugins} plugin${r.plugins === 1 ? '' : 's'}`, title: r.error || '' }),
        el('code', { text: r.url }),
        el('span', { text: signer(r) }),
        r.allow_unsigned ? el('span', { class: 'pill warn', text: 'Unsigned installs allowed' }) : null,
      ])) : [el('div', { class: 'store-source', text: 'None: the store lists nothing until a source is added.' })]),
      this.data.sources_locked
        ? el('div', { class: 'store-source', text: "Set by this deployment's environment (PALANTARR_REGISTRY_INDEXES): change them there." })
        : null,
    ]);
  }

  /** The sources are this plugin's `Sources` setting: its settings, where
   *  each is added, removed or allowed unsigned installs. */
  async manageSources() {
    const shown = await this.host.showPlugin('registry', { settings: true });
    if (!shown) this.host.toast("The store's settings couldn't be opened.", true);
  }

  /** What a listing is for, each use in words. */
  useLabels(l) {
    const uses = this.data.uses || [];
    return (l.uses || []).map((id) => (uses.find((u) => u.id === id) || { label: id }).label);
  }

  async refreshAll() {
    await Promise.all([
      this.load(false),
      // It tells its own failures (the app's boot notice and the Doctor).
      this.host.refresh ? this.host.refresh() : Promise.resolve(),
    ]);
  }

  /** Installs or updates a plugin via the active host (in-process Wasm or
   *  Kubernetes installer), with the permissions the admin approved. */
  async installHosted(l, isUpdate = false, approve = []) {
    const isK8s = this.data?.host?.mode === 'kubernetes';
    this.busy.set(l.id, isUpdate ? 'Updating…' : (isK8s ? 'Deploying…' : 'Installing…'));
    this.render();
    try {
      await this.host.call('POST', 'install', { body: { id: l.id, approve } });
      this.host.toast(isK8s
        ? `${l.name}: ${isUpdate ? 'deployment updated' : 'pod deployed'} (it will register once ready)`
        : `${l.name}: ${isUpdate ? 'updated' : 'installed'}`);
      this.state.open = '';
      // Installed: its settings next, once it registers.
      if (!isUpdate) {
        this.busy.set(l.id, 'Waiting for it to register…');
        this.render();
        if (await this.registered(l.id)) await this.openSettings(l);
        else this.host.toast(`${l.name} hasn't registered yet. When it does, set it up with the settings button on its card.`);
      }
    } catch (e) {
      this.host.toast(`Couldn't ${isUpdate ? 'update' : 'install'} ${l.name}: ${e.message || e}`, true);
    } finally {
      this.busy.delete(l.id);
      await this.refreshAll();
    }
  }

  /** Whether a plugin is running, asked until it is or the wait is over. */
  async registered(id) {
    const until = Date.now() + REGISTER_WAIT_MS;
    for (;;) {
      let failed = null;
      try {
        this.data = await this.host.call('GET', 'listings');
        if ((this.data.listings || []).some((x) => x.id === id && x.state === 'running')) return true;
      } catch (e) {
        failed = e;
      }
      if (Date.now() >= until) {
        if (failed) throw new Error(`it's installed, but whether it runs can't be read: ${failed.message || failed}`);
        return false;
      }
      await new Promise((r) => setTimeout(r, REGISTER_POLL_MS));
    }
  }

  /** A plugin's settings, in the app's inspector: first, with what it
   *  still needs. Answers whether it was there to show. */
  async openSettings(l) {
    const shown = await this.host.showPlugin(l.id, { settings: true });
    if (!shown) this.host.toast(`${l.name} hasn't registered yet: its settings open once it has.`, true);
    return shown;
  }

  /** Uninstalls a UI-managed plugin from the active host (in-process Wasm or Kubernetes installer). */
  async uninstallHosted(l) {
    const isK8s = l.installed?.install?.kind === 'kubernetes' || this.data?.host?.mode === 'kubernetes';
    const msg = isK8s
      ? `Uninstall ${l.name}? This deletes its Kubernetes Deployment and Service.`
      : `Uninstall ${l.name}? This stops the in-process plugin and deletes its .wasm artifact.`;
    if (!(await this.host.confirm(msg))) return;
    this.busy.set(l.id, 'Uninstalling…');
    this.render();
    try {
      await this.host.call('POST', 'uninstall', { body: { id: l.id } });
      this.host.toast(`${l.name}: uninstalled`);
      this.state.open = '';
    } catch (e) {
      this.host.toast(`Couldn't uninstall ${l.name}: ${e.message || e}`, true);
    } finally {
      this.busy.delete(l.id);
      await this.refreshAll();
    }
  }

  /** Forgets a missing plugin: clears it from the installed list and Doctor. */
  async forget(l) {
    if (!(await this.host.confirm(`Forget ${l.name}? This clears it from the Plugins list and the Doctor. If it starts running again, it will reappear.`))) return;
    this.busy.set(l.id, 'Forgetting…');
    this.render();
    try {
      await this.host.call('POST', 'forget', { body: { id: l.id } });
      this.host.toast(`${l.name}: forgotten`);
      this.state.open = '';
    } catch (e) {
      this.host.toast(`Not forgotten: ${e.message || e}`, true);
    } finally {
      this.busy.delete(l.id);
      await this.refreshAll();
    }
  }

  card(l, grid) {
    // What's open on the card: <id>:install, :update or :uninstall.
    const openAs = (what) => this.state.open === `${l.id}:${what}`;
    const toggle = (what) => () => { this.state.open = openAs(what) ? '' : `${l.id}:${what}`; this.renderGrid(grid); };
    const version = (l.versions || [])[0];
    const i = l.installed;
    const install = i && i.install;
    const running = l.state === 'running';
    const missing = i && l.state === 'not_heard';
    const host = this.data && this.data.host;
    const hostMode = this.data && this.data.host_error ? 'unknown' : host && host.enabled ? host.mode : 'disabled';
    const hasWasm = !!(version && version.wasm);
    const hasImage = !!(version && version.image);
    const canOneClick = (hostMode === 'wasm' && hasWasm) || (hostMode === 'kubernetes' && hasImage);
    // What its newest version can't do without that this server lacks:
    // neither installed nor updated to.
    const lacks = l.lacks || [];
    const isWasm = !!(install && install.kind === 'wasm');
    const isK8sManaged = !!(install && install.kind === 'kubernetes' && hostMode === 'kubernetes');
    const wasmLocked = isWasm && install.name && install.name !== 'ui';
    const where = i ? installLabel(install && install.kind) : null;
    const sub = [KINDS[l.kind] || l.kind, i && i.version ? `v${i.version}` : version && `v${version.version}`, where, wasmLocked ? `managed by ${install.name}` : null].filter(Boolean).join(' · ');
    const actions = [];
    const busyLabel = this.busy && this.busy.get(l.id);
    if (running && !busyLabel) actions.push(iconButton('settings', `${l.name} settings`, () => this.openSettings(l)));
    if (busyLabel) {
      actions.push(el('button', { class: 'btn', type: 'button', disabled: '', text: busyLabel }));
    } else if (missing) {
      // Missing / stopped: only offer Forget (no install, update, or uninstall).
      actions.push(el('button', { class: 'btn', type: 'button', text: 'Forget', onclick: () => this.forget(l) }));
    } else if (i && (isWasm || isK8sManaged)) {
      if (wasmLocked) {
        actions.push(el('span', { class: 'pill', text: `Managed by ${install.name}`, title: 'Change PALANTARR_PLUGINS or mounted files to add/remove this plugin' }));
      } else {
        const canUpdate = isK8sManaged ? hasImage : hasWasm;
        if (l.update && canUpdate && !lacks.length) actions.push(iconButton('update', `Update ${l.name} to v${l.update}`, () => this.installHosted(l, true)));
        actions.push(iconButton('remove', `Uninstall ${l.name}`, () => this.uninstallHosted(l)));
      }
    } else if (i) {
      if (l.update && instructions(l, install) && !lacks.length) actions.push(iconButton('update', `Update ${l.name} to v${l.update}`, toggle('update')));
      actions.push(iconButton('remove', `Uninstall ${l.name}`, async () => {
        if (openAs('uninstall') || await this.host.confirm(`Uninstall ${l.name}? Removing it can delete its data. Next: how to remove it.`)) toggle('uninstall')();
      }));
    } else if (l.status === 'planned') actions.push(el('span', { class: 'pill', text: 'Planned' }));
    else if (lacks.length) { /* The card says why. */ }
    else if (canOneClick) {
      // What it asks for is shown before it's installed: an admin approves
      // each, or not.
      const asks = (version.permissions || []).length;
      actions.push(el('button', { class: 'btn btn-primary', type: 'button', text: asks && openAs('permissions') ? 'Close' : 'Install',
        onclick: asks ? toggle('permissions') : () => this.installHosted(l, false) }));
      if (instructions(l)) {
        actions.push(el('button', { class: 'btn', type: 'button', text: openAs('install') ? 'Close' : 'Manual', onclick: toggle('install') }));
      }
    } else if (instructions(l)) {
      actions.push(el('button', { class: openAs('install') ? 'btn' : 'btn btn-primary', type: 'button', text: openAs('install') ? 'Close' : 'Install',
        onclick: toggle('install') }));
    }
    const how = !i && openAs('permissions') ? this.permissions(l, version)
      : !i && openAs('install') ? this.how(l, instructions(l))
      : i && !missing && openAs('update') ? this.how(l, instructions(l, install), true)
        : i && !missing && openAs('uninstall') ? this.uninstall(l) : null;
    const stateTag = i ? el('span', {
      class: 'pill' + (running && !i.off ? ' ok' : ' warn'),
      text: running && i.off ? 'Off' : STATES[l.state],
    }) : null;
    const regObj = (this.data && this.data.registries || []).find((r) => r.url === l.registry);
    const hasSigner = !!(l.signer || (regObj && regObj.signer));
    // Signed or not: as the server verified it, once it runs; before, as its
    // registry says it will be.
    const t = i && i.trust;
    const sigTag = t
      ? el('span', t.signed
        ? { class: 'pill' + (t.trusted_signer ? ' ok' : ' warn'), text: t.trusted_signer ? 'Signed' : 'Signed, not trusted', title: `Signed by ${t.identity || t.issuer || 'cosign'}` }
        : { class: 'pill', text: 'Unsigned', title: 'No signature' })
      : !i && hasSigner ? el('span', { class: 'pill ok', text: 'Signed', title: `Verified via ${(l.signer || regObj.signer).issuer}` }) : null;
    const statusTag = l.status !== 'planned' && STATUSES[l.status]
      ? el('span', { class: 'pill' + (l.status === 'deprecated' ? ' warn' : ''), text: STATUSES[l.status] }) : null;
    const updateTag = l.update ? el('span', { class: 'pill warn', text: `v${l.update} available` }) : null;
    const lacksTag = lacks.length
      ? el('span', { class: 'pill warn', text: `Update palantarr first: needs ${lacks.join(', ')}`, title: `${l.name}'s newest version can't do without what this server doesn't have` }) : null;
    const shots = (l.screenshots || []).filter((x) => x && typeof x.src === 'string' && /^(?:\/api\/v1\/plugins\/|assets\/|https?:\/\/)/.test(x.src));
    return el('div', { class: 'store-card' + (how || openAs('details') || openAs('screenshots') ? ' is-open' : '') + (i && !running ? ' is-off' : '') }, [
      el('div', { class: 'store-head' }, [
        this.palantarr.picture(l.icon, { of: l.name, class: 'store-icon', instead: () => el('div', { class: 'store-icon' }) }),
        el('div', { class: 'flex-1 min-w-0' }, [el('div', { class: 'store-name', text: l.name }), el('div', { class: 'store-sub', text: sub })]),
      ]),
      // Its own row: beside the name, they squeeze it on a narrow card.
      statusTag || sigTag || updateTag || lacksTag || stateTag
        ? el('div', { class: 'store-badges' }, [statusTag, sigTag, updateTag, lacksTag, stateTag]) : null,
      (l.uses || []).length ? el('div', { class: 'store-uses' }, (l.uses || []).map((id) => {
        const u = (this.data.uses || []).find((x) => x.id === id) || { label: id, describe: '' };
        return el('span', { class: 'store-use', text: u.label, title: u.describe });
      })) : null,
      el('div', { class: 'store-desc', text: l.description }),
      // Running, and adding nothing until an admin says: its details have
      // the switch, or lead to it.
      running && i.off ? el('div', { class: 'callout warn' }, [
        el('div', { text: i.off }),
        el('button', { class: 'btn mt-6', type: 'button', text: 'Open its details', onclick: () => this.openSettings(l) }),
      ]) : null,
      // Installed by the server's installer, it's under the palantarr chart's
      // network policies.
      !i && hostMode === 'kubernetes' && l.upstream === 'local' ? el('div', { class: 'store-sub', text: LOCAL_NOTE }) : null,
      // What it provides: a chip per kind, the same height on every card;
      // the names when the card is expanded.
      i && i.provides.length ? el('button', {
        class: 'store-chips', type: 'button', 'aria-expanded': openAs('details') ? 'true' : 'false',
        title: openAs('details') ? 'Hide what it provides' : 'Show what it provides', onclick: toggle('details'),
      }, i.provides.map((p) => el('span', { class: 'tag' }, [p.media_type ? el('span', { class: 'store-dot' }) : null, p.label]))) : null,
      i && openAs('details') ? el('dl', { class: 'store-details' }, i.provides.filter((p) => p.details.length)
        .flatMap((p) => [el('dt', { text: p.kind }), el('dd', { text: p.details.join(', ') })])) : null,
      i && i.last_seen_secs != null ? el('div', { class: 'store-sub', text: `Last heard ${i.last_seen_secs}s ago` }) : null,
      !i && ((l.media_types || []).length || (l.offers || []).length)
        ? el('div', { class: 'store-tags' }, [
          ...(l.media_types || []).map((t) => el('span', { class: 'tag', text: t })),
          ...(l.offers || []).map((o) => el('span', { class: 'tag', text: (this.data.capabilities || {})[o] || o, title: o })),
        ])
        : null,
      el('div', { class: 'store-foot' }, [
        l.source ? el('a', { href: l.source, target: '_blank', rel: 'noopener', text: 'Source' }) : null,
        l.docs ? el('a', { href: l.docs, target: '_blank', rel: 'noopener', text: 'Docs' }) : null,
        shots.length ? el('button', {
          class: 'store-link-btn', type: 'button', 'aria-expanded': openAs('screenshots') ? 'true' : 'false',
          text: openAs('screenshots') ? 'Hide preview' : `Preview (${shots.length})`, onclick: toggle('screenshots'),
        }) : null,
        actions.length ? el('div', { class: 'store-actions' }, actions) : null,
      ]),
      openAs('screenshots') && shots.length ? this.screenshots(l, shots) : null,
      how,
    ]);
  }

  shot(s) {
    return this.palantarr.picture(s.src, {
      of: s.caption, alt: s.caption, instead: () => el('span', { class: 'muted text-sm', text: "This picture didn't load." }),
    });
  }

  /** Pre-install screenshot gallery for a plugin's views and widgets. */
  screenshots(l, shots) {
    const kindLabel = (k) => (k === 'view' ? 'View' : k === 'widget' ? 'Widget' : null);
    return el('div', { class: 'store-shots' }, shots.map((s) => el('figure', { class: 'store-shot' }, [
      el('button', {
        class: 'store-shot-btn', type: 'button', title: `Open ${s.caption}`,
        onclick: () => this.openLightbox(l, s),
      }, [this.shot(s)]),
      el('figcaption', {}, [
        el('span', { text: s.caption }),
        kindLabel(s.kind) ? el('span', { class: 'pill', text: kindLabel(s.kind) }) : null,
      ]),
    ])));
  }

  /** Full-size screenshot preview, closed by Escape or clicking outside. */
  openLightbox(l, shot) {
    const close = () => {
      box.remove();
      window.removeEventListener('keydown', onKey);
    };
    const onKey = (e) => { if (e.key === 'Escape') close(); };
    const box = el('div', {
      class: 'store-lightbox', role: 'dialog', 'aria-label': `${l.name}: ${shot.caption}`,
      onclick: (e) => { if (e.target === box) close(); },
    }, [
      el('div', { class: 'store-lightbox-box' }, [
        el('div', { class: 'store-lightbox-head' }, [
          el('span', { text: `${l.name} — ${shot.caption}` }),
          el('button', { class: 'btn', type: 'button', text: 'Close', onclick: close }),
        ]),
        this.shot(shot),
      ]),
    ]);
    window.addEventListener('keydown', onKey);
    this.appendChild(box);
  }

  // What a version asks for, each approved or not, before it's installed;
  // later, on its Settings.
  permissions(l, version) {
    const boxes = (version.permissions || []).map((p) => {
      const input = el('input', { type: 'checkbox', checked: '' });
      input.dataset.permission = p;
      return el('label', { class: 'store-sub flex gap-6 items-center' }, [input, permissionLabel(p)]);
    });
    return el('div', { class: 'store-how' }, [
      el('div', { class: 'store-sub', text: `${l.name} asks for these. It gets only those you approve; you can change them later in its Settings.` }),
      ...boxes,
      el('button', { class: 'btn btn-primary mt-6', type: 'button', text: 'Install', onclick: () => {
        const approve = boxes.map((b) => b.querySelector('input')).filter((x) => x.checked).map((x) => x.dataset.permission);
        return this.installHosted(l, false, approve);
      } }),
    ]);
  }

  block(title, text) {
    return el('div', {}, [
      el('h4', { text: title }),
      el('pre', {}, [el('code', { text })]),
      el('button', { class: 'btn mt-6', type: 'button', text: 'Copy', onclick: () => this.host.copyText(text).then(() => this.host.toast('Copied'), (err) => {
        console.error("The command wasn't copied", err);
        this.host.toast("This browser didn't allow copying: select it instead", true);
      }) }),
    ]);
  }

  // Installing (or updating to) the newest version, by hand: there's no
  // installer yet.
  how(l, how, update) {
    const install = l.installed && l.installed.install;
    const kind = update && install ? install.kind : null;
    if (kind === 'helm') {
      const where = install.namespace ? `${how.release} in namespace ${install.namespace}` : how.release;
      return el('div', { class: 'store-how' }, [
        el('div', { class: 'store-sub', text: `Update to version ${how.version} (Helm release ${where}). If managed declaratively (GitOps), update the image tag in your cluster config instead of running helm upgrade. It re-registers when it starts.` }),
        how.local ? el('div', { class: 'store-sub', text: LOCAL_NOTE }) : null,
        this.block('If installed directly with Helm', how.helm),
      ]);
    }
    if (kind === 'compose') {
      return el('div', { class: 'store-how' }, [
        el('div', { class: 'store-sub', text: `Update service ${how.service} to version ${how.version} in compose.yaml, then run docker compose up -d. It re-registers when it starts.` }),
        this.block('With Docker Compose (its service in compose.yaml, at the new image)', how.compose),
      ]);
    }
    const lead = update
      ? `Update to version ${how.version} the way it was installed. If managed declaratively (GitOps), update the image tag in your cluster config. It re-registers when it starts.`
      : `Version ${how.version}. Deploy it beside palantarr; it appears here once it registers. Its settings can go in its values file or environment, or be entered here once it registers.`;
    return el('div', { class: 'store-how' }, [
      el('div', { class: 'store-sub', text: lead }),
      how.local ? el('div', { class: 'store-sub', text: LOCAL_NOTE }) : null,
      update ? null : el('button', { class: 'btn mt-6', type: 'button', text: 'Open its settings', title: 'Once it has registered', onclick: () => this.openSettings(l) }),
      this.block(update ? 'With the Helm chart (if installed directly)' : 'With the Helm chart (or apply the same values declaratively)', how.helm),
      this.block(update ? 'With Docker Compose (its service in compose.yaml, at the new image)' : 'With Docker Compose (a service in compose.yaml)', how.compose),
    ]);
  }

  // Uninstalling a running external plugin, by hand: once it stops answering,
  // its card switches to Forget.
  uninstall(l) {
    const install = l.installed && l.installed.install;
    const kind = install && install.kind;
    const release = (kind === 'helm' && install.name) || `palantarr-plugin-${l.id}`;
    const ns = kind === 'helm' && install.namespace ? ` -n ${install.namespace}` : '';
    const service = (kind === 'compose' && install.name) || `plugin-${l.id}`;
    if (kind === 'helm') {
      const where = install.namespace ? `${release} in namespace ${install.namespace}` : release;
      return el('div', { class: 'store-how' }, [
        el('div', { class: 'store-sub', text: `Installed via Helm (release ${where}). If managed declaratively (GitOps), remove it from your cluster config instead of running helm uninstall. Once it stops answering, you can forget it from this list.` }),
        this.block('If installed directly with Helm', `helm uninstall ${release}${ns}`),
      ]);
    }
    if (kind === 'compose') {
      return el('div', { class: 'store-how' }, [
        el('div', { class: 'store-sub', text: `Installed via Docker Compose (service ${service}). Remove it from compose.yaml and apply. Once it stops answering, you can forget it from this list.` }),
        this.block('With Docker Compose', `# remove the ${service} service from compose.yaml, then:\ndocker compose up -d --remove-orphans`),
      ]);
    }
    return el('div', { class: 'store-how' }, [
      el('div', { class: 'store-sub', text: 'Remove it the way it was installed. If managed declaratively (GitOps), remove it from your cluster config. Once it stops answering, you can forget it from this list.' }),
      this.block('With the Helm chart (if installed directly)', `helm uninstall ${release}`),
      this.block('With Docker Compose', `# remove the ${service} service from compose.yaml, then:\ndocker compose up -d --remove-orphans`),
    ]);
  }
}

customElements.define('palantarr-store', StoreView);
