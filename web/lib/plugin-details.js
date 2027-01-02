// The Plugins page's fallback table, and a plugin's details: what it
// provides, its permissions, its signature and trust, and its settings.

import { api, isDemo, openServer } from './api.js';
import { el, failed, installLabel, permissionLabel, toast } from './dom.js';
import { dataTable } from './table.js';
import { afterSave, fieldValue, forgotten, placeholder, settingMissing, settingInput, startingValue, unmetNeeds } from './plugin-settings.js';
import { notSaved } from './failures.js';
import { cache, can, mine, openInspector, pageHead, props, refreshMediaTypes, route, typeDot } from '../app.js';
import { openDocsModal } from './docs.js';
import { hostOf, onServer, runHere } from './followed.js';
import { refreshDoctor } from './doctor.js';
import { renderView } from './nav.js';
import { accountPanel } from './plugin-account.js';
import { pluginRows } from './plugin-rows.js';
import { isPinned, programControl } from './program-grant.js';
import { takenPanel } from './taken.js';
import { takeOverPanel } from './take-over.js';
import { switchPanel } from './plugin-switch.js';
import { showSettings } from './settings.js';
import { confirmDialog } from './dialogs.js';

/** The live view that is the Plugins page (`plugins_page`), if there's one. */
export const storeView = () => cache.contributions.views.find((v) => v.plugins_page);

/** Plugin `id`'s details, as `showPlugin`, or at its `permissions`: whether
 *  it was there to show. One just installed may not be in the cache yet, so
 *  it's read once more. */
export async function openPlugin(id, { permissions = false, ...opts } = {}) {
  const find = () => cache.plugins.find((x) => x.id === id);
  if (!find()) await refreshMediaTypes();
  const p = find();
  if (!p) return false;
  showPlugin(p, opts);
  const asked = permissions && document.getElementById(`permissions-${id}`);
  if (asked) asked.scrollIntoView({ block: 'start' });
  return true;
}

// ── Plugins ───────────────────────────────────────────────────────────
// The Plugins page: a live plugin's view that declares `plugins_page` (the
// store, with what's installed), or, while none runs, this table of what's
// running, so plugins can always be managed. One who can't manage plugins
// isn't offered the store, so sees the table, not told it's down; nor is a
// device whose plugins come from the server it follows.
export async function renderPlugins(params) {
  await refreshMediaTypes();
  const page = storeView();
  if (page) {
    const p = new URLSearchParams(params);
    p.set('plugin', page.plugin);
    p.set('id', page.id);
    return renderView(p);
  }
  const wrap = el('div', {});
  wrap.appendChild(pageHead('Plugins', 'Everything palantarr does comes from plugins'));
  const body = el('div', { class: 'page-body' });
  wrap.appendChild(body);
  if (!cache.keepsCopyOf && !cache.plugins.some((p) => p.runs_on)) {
    if (can('manage_plugins')) body.appendChild(el('div', { class: 'notice' }, "The plugin store isn't running: this is what's registered here."));
    body.appendChild(registeredHere());
    return wrap;
  }
  // A device's plugins come from the server it follows, not from a store:
  // what that server runs, and has for this device, to install where it's
  // only offered. The panel stays as the rest is drawn again, with its focus.
  const [there, here] = [el('p', { class: 'muted' }), el('div', {})];
  const draw = () => {
    there.replaceChildren(...onServer(cache.plugins, pluginDetailsLink));
    here.replaceChildren(runHere(cache.plugins).length ? registeredHere() : el('p', { class: 'muted' }, 'No plugins run on this device yet.'));
  };
  draw();
  const again = async () => { await refreshMediaTypes(); draw(); };
  body.append(...[there, can('manage_plugins') ? takenPanel({ changed: again }) : null, here].filter(Boolean));
  return wrap;
}

/** The plugins registered with this server, as a table. */
function registeredHere() {
  const rows = pluginRows(runHere(cache.plugins));
  if (!rows.length) {
    return el('div', { class: 'empty-state' }, [
      el('h3', {}, 'No plugins registered'),
      el('div', {}, 'A plugin registers itself when it starts. See Plugins in the documentation.'),
      el('div', { class: 'mt-12' }, el('button', { class: 'btn', onclick: () => openDocsModal('administering/plugins.md') }, 'How to add one')),
    ]);
  }
  return dataTable([
    {
      label: 'Plugin', value: (r) => r.name,
      render: (r) => (r.plugin
        ? pluginDetailsLink(r.plugin)
        : el('span', {}, r.name)),
    },
    {
      label: 'State', value: (r) => r.state, filterChoices: true,
      render: (r) => el('span', { class: 'tag' + (r.state === 'Running' ? ' ok' : ' warn'), title: (r.plugin && r.plugin.off) || '' }, r.state),
    },
    {
      label: 'Provides', value: (r) => r.provides.map((p) => p.text).join(', '),
      render: (r) => el('span', { class: 'inline-flex gap-10 flex-wrap' }, r.provides.length
        ? r.provides.map((p) => el('span', { class: 'inline-flex gap-5 items-center' }, [p.dot ? typeDot(p.dot) : null, p.text]))
        : [el('span', { class: 'muted' }, r.plugin ? 'nothing yet' : 'not running')]),
    },
    { label: 'Runs', value: (r) => pluginRunsLabel(r), filterChoices: true },
    { label: 'Version', value: (r) => r.version || '' },
    {
      label: 'Last heard', value: (r) => (r.plugin ? r.plugin.last_seen_secs : Infinity), sort: 'number', filter: false,
      render: (r) => (r.plugin ? `${r.plugin.last_seen_secs}s ago` : ''),
    },
  ], rows, { emptyText: 'No plugins match.', persist: mine().slot('tablefilters.plugins') });
}

const pluginDetailsLink = (p) => el('a', { href: '#', class: 'link', onclick: (e) => { e.preventDefault(); showPlugin(p); } }, p.name);

function pluginRunsLabel(r) {
  return installLabel(r.plugin && r.plugin.install && r.plugin.install.kind);
}

function pluginInstallSummary(p) {
  const i = p.install;
  if (!i) return '';
  const parts = {
    wasm: [i.name],
    helm: [i.name && `release ${i.name}`, i.namespace && `namespace ${i.namespace}`],
    compose: [i.name && `service ${i.name}`],
    kubernetes: [i.name, i.namespace && `namespace ${i.namespace}`],
  }[i.kind];
  if (!parts) return '';
  const known = parts.filter(Boolean);
  return known.length ? `${installLabel(i.kind)}: ${known.join(', ')}` : installLabel(i.kind);
}

/** A plugin's details and settings. With `settings`, as after installing
 *  it: its settings come first, with what it still needs. */
export function showPlugin(p, { settings: setUp = false } = {}) {
  const { url, last_seen_secs, install, trust, runs_on, off, switch: _, ...manifest } = p;
  // One the server followed runs is managed on that server's own page.
  const manages = !isDemo() && !runs_on && can('manage_plugins');
  const settingsForm = (p.settings || []).length && manages ? pluginSettingsForm(p, { setUp }) : null;
  openInspector('Plugin', [
    el('h2', {}, p.name),
    el('div', { class: 'muted' }, `${p.id} · v${p.version}`),
    runs_on ? el('p', {}, [`Runs on ${hostOf(runs_on)}, which keeps its settings. `, el('button', { class: 'btn btn-xs', type: 'button', onclick: () => openServer(runs_on) }, "Open that server's page")]) : null,
    switchPanel(p, { turn: manages ? (on) => turnPlugin(p, on, setUp) : null, settings: showSettings, toast }),
    setUp ? settingsForm : null,
    manages && (p.replaces || []).length ? takeOverPanel(p.name, {
      read: () => api.replacedPlugins(p.id), take: (from) => api.takeOver(p.id, from), confirm: confirmDialog, toast,
    }) : null,
    props([
      ['Reached at', url],
      ['Installed via', pluginInstallSummary(p)],
      ['Signature', runs_on ? '' : signatureSummary(trust)],
      ['Screens', trust && trust.effective_in_app ? 'In-app (same-origin web component)' : 'Framed (sandboxed iframe)'],
      // What its screens reach from the browser: granted only when signed
      // by a signer this deployment trusts.
      ['Screens reach', (p.connect || []).length
        ? `${p.connect.join(', ')} (${trust && trust.trusted_signer ? 'allowed: a trusted signer' : 'not allowed: no trusted signer'})`
        : ''],
      ['Contract', p.api_version],
      ['Last heard', runs_on ? '' : `${last_seen_secs}s ago`],
      ['Offers', p.media_types.map((t) => t.name).join(', ')],
      // What it adds to the app beyond media.
      ['Views', (p.views || []).map((v) => `${v.label} (${v.section || 'main'})`).join(', ')],
      ['Slots it offers', (p.slots || []).map((x) => x.label).join(', ')],
      ['Viewers', (p.viewers || []).map((v) => v.label).join(', ')],
      ['Fills', (p.fills || []).map((f) => `${f.label} (${f.slot})`).join(', ')],
      ['Offers services', (p.offers || []).map((o) => o.capability + (o.tags && o.tags.length ? ` [${o.tags.join(', ')}]` : '')).join(', ')],
      ['Needs services', (p.needs || []).map((n) => n.capability).join(', ')],
      ['Subscriptions', (p.subscriptions || []).join(', ')],
      ['Scheduled jobs', (p.jobs || []).map((j) => `${j.label} (${j.cron || `every ${j.interval_secs}s`})`).join(', ')],
    ]),
    manages ? pluginTrustControl(p, trust) : null,
    manages ? pluginPermissions(p) : null,
    setUp ? null : settingsForm,
    el('div', { class: 'group-head p-0 mt-18' }, 'Manifest'),
    el('pre', {}, JSON.stringify(manifest, null, 2)),
  ]);
}

/** Turns `p` on or off, then draws the app again with what it adds, or
 *  without: its details stay open, the focus on its switch. */
async function turnPlugin(p, on, setUp) {
  await api.switchPlugin(p.id, on);
  await Promise.all([refreshMediaTypes(), refreshDoctor()]);
  await route();
  const now = cache.plugins.find((x) => x.id === p.id);
  if (!now) return;
  showPlugin(now, { settings: setUp });
  const button = document.getElementById(`switch-${p.id}`);
  if (button) button.focus();
}

/** What a plugin asks for and whether each is approved, each switchable: a
 *  plugin gets nothing it wasn't approved for. */
function pluginPermissions(p) {
  const box = el('div', { class: 'plugin-settings', id: `permissions-${p.id}` }, [
    el('div', { class: 'group-head p-0 mt-18' }, 'Permissions'),
  ]);
  const list = el('div', { class: 'rows' }, el('div', { class: 'muted text-sm' }, 'Loading…'));
  box.appendChild(list);
  const load = async () => {
    try {
      const view = await api.brokerGrants();
      const mine = (view.grants || []).filter((g) => g.consumer === p.id);
      if (!mine.length) {
        list.replaceChildren(el('div', { class: 'muted text-sm' }, 'It asks for none.'));
        return;
      }
      list.replaceChildren(...mine.map((g) => {
        const on = !!g.effective_allowed;
        if (isPinned(g)) {
          return el('div', { class: 'row static' }, [
            el('span', { class: 'tag ' + (on ? 'ok' : 'warn') }, on ? 'Approved' : 'Not approved'),
            el('span', { class: 'row-title' }, permissionLabel(g.capability)),
            el('span', { class: 'row-sub' }, [g.reason, g.path && `at ${g.path}`].filter(Boolean).join(' · ')),
            el('span', { class: 'row-meta' }, programControl(g, view, load)),
          ]);
        }
        const decide = async () => {
          try {
            await api.setBrokerGrant(g.consumer, g.capability, !on);
            toast(`${p.name}: ${permissionLabel(g.capability)} ${on ? 'revoked' : 'approved'}`);
          } catch (e) { toast(notSaved(e), true); }
          await load();
        };
        const button = el('button', { class: 'btn btn-xs', type: 'button', onclick: decide }, on ? 'Revoke' : 'Approve');
        return el('div', { class: 'row static' }, [
          el('span', { class: 'tag ' + (on ? 'ok' : 'warn') }, on ? 'Approved' : 'Not approved'),
          el('span', { class: 'row-title' }, permissionLabel(g.capability)),
          el('span', { class: 'row-sub' }, g.reason || ''),
          el('span', { class: 'row-meta' }, button),
        ]);
      }));
    } catch (e) {
      list.replaceChildren(failed("Couldn't load its permissions", e, load));
    }
  };
  load();
  return box;
}

// A plugin was refused a permission: an admin reviews its permissions there
// and then; anyone else is told whom to ask.
window.addEventListener('palantarr:permission-refused', (e) => {
  const { plugin, permission } = e.detail || {};
  const p = (cache.plugins || []).find((x) => x.id === plugin);
  if (p && !p.runs_on && can('manage_plugins')) {
    showPlugin(p);
    toast(`${p.name} needs approval: ${permissionLabel(permission)}`, true);
  } else {
    toast(`${plugin} needs an admin${p && p.runs_on ? ` of ${hostOf(p.runs_on)}` : ''} to approve: ${permissionLabel(permission)}`, true);
  }
});

/** A plugin's signature, and whether its signer is one this deployment trusts. */
function signatureSummary(trust) {
  if (!trust || !trust.signed) return 'Unsigned';
  const who = trust.identity || trust.issuer || 'cosign';
  return trust.trusted_signer ? `Verified, trusted signer (${who})` : `Verified, signer not trusted (${who})`;
}

function pluginTrustControl(p, trust) {
  const signed = !!(trust && trust.trusted_signer);
  const current = (trust && trust.ui_mode) || 'default';
  const select = el('select', { class: 'field-input', 'aria-label': 'Screen isolation mode' }, [
    el('option', { value: 'default', selected: current === 'default' },
      signed ? 'Default (in-app: trusted signer)' : 'Default (framed: no trusted signer)'),
    el('option', { value: 'in_app', selected: current === 'in_app' }, 'In-app (same-origin)'),
    el('option', { value: 'framed', selected: current === 'framed' }, 'Framed (sandboxed iframe)'),
  ]);
  const note = el('div', { class: 'muted text-xs mt-4' },
    signed
      ? `Signed by a trusted signer${trust.issuer ? ` (${trust.issuer})` : ''}: runs in-app by default.`
      : 'No trusted signer: runs in a sandboxed iframe by default. Running it in-app gives it full access as the signed-in user and triggers a Doctor warning.');
  select.addEventListener('change', async () => {
    const next = select.value;
    if (next === 'in_app' && !signed && !window.confirm(`${p.name} has no trusted signer. Running its screens in the app gives it everything you can do.\n\nAllow in-app screens anyway?`)) {
      select.value = current;
      return;
    }
    try {
      const updated = await api.setPluginTrust(p.id, next);
      p.trust = updated;
      toast(`${p.name}: screens now ${updated.effective_in_app ? 'in-app' : 'framed'}`);
      await Promise.all([refreshMediaTypes(), refreshDoctor()]);
    } catch (e) {
      select.value = current;
      toast(notSaved(e), true);
    }
  });
  return el('div', { class: 'plugin-settings' }, [
    el('div', { class: 'group-head p-0 mt-18' }, 'Screen trust'),
    select,
    note,
  ]);
}

/** A field that can't be sent as it is: `input` the one to go back to. */
class FieldError extends Error {
  constructor(message, input) { super(message); this.input = input; }
}

let helpIds = 0;
/** `text` on what `input` is for, read out with it. */
function helpFor(input, text) {
  if (!text) return null;
  const help = el('span', { class: 'muted text-xs plugin-setting-help', id: `setting-help-${++helpIds}` }, text);
  if (input) input.setAttribute('aria-describedby', help.id);
  return help;
}

// What the plugin's settings come from, in words.
const SOURCE = { env: 'set by its environment', stored: 'set here', default: 'its default', missing: 'not set', invalid: 'not a valid value', saved: 'saved: in use within a minute' };

/** A list setting's entry as it's sent: each field by its kind, blanks left
 *  out, and (with `keep`) which stored entry it was, so its secrets stay.
 *  Throws for a number that isn't one, `where` it is said first. */
function listPayloadEntry(fields, item, keep, where = '') {
  const out = {};
  for (const f of fields) {
    const raw = item.data[f.id];
    if (f.kind === 'bool') {
      if (raw === true || raw === false) out[f.id] = raw;
      continue;
    }
    const { value, error } = fieldValue(f, raw, item.unreadable.has(f.id));
    if (error) throw new FieldError(where + error, item.controls && item.controls.get(f.id));
    if (value != null) out[f.id] = value;
  }
  if (keep && item.keepIndex != null) out.__keep_index = item.keepIndex;
  return out;
}

/** The media types there are here, and on the server followed. */
const allTypes = () => [...((cache.followed && cache.followed.media_types) || []), ...cache.mediaTypes];

/** One entry of list setting `list.x`, its fields editable (unless
 *  locked), with Test (when the setting is testable) and Remove. */
function listEntry(p, list, item, idx) {
  const { x, fields, locked, secrets } = list;
  const statusEl = el('div', { class: 'plugin-list-test-result' });
  const titleEl = el('strong', { class: 'text-sm' }, item.data.name || `Entry ${idx + 1}`);
  item.controls = new Map();
  const fieldNodes = fields.map((f) => {
    const isSecret = f.kind === 'secret';
    const secretSet = isSecret && item.secrets.includes(f.id);
    const ctrl = settingInput(f, {
      types: allTypes(),
      value: item.data[f.id],
      disabled: locked || (isSecret && !secrets),
      placeholder: placeholder(f, secretSet, 'Set: leave blank to keep'),
    });
    ctrl.setAttribute('aria-label', f.label);
    if (f.required) ctrl.setAttribute('aria-required', 'true');
    item.controls.set(f.id, ctrl);
    ctrl.addEventListener(ctrl.tagName === 'SELECT' ? 'change' : 'input', () => {
      item.data[f.id] = f.kind !== 'bool' ? ctrl.value : ctrl.value === '' ? null : ctrl.value === 'true';
      if (ctrl.validity && ctrl.validity.badInput) item.unreadable.add(f.id); else item.unreadable.delete(f.id);
      list.changed();
      if (f.id !== 'name') return;
      titleEl.textContent = ctrl.value.trim() || `Entry ${idx + 1}`;
      if (removeBtn) removeBtn.setAttribute('aria-label', `Remove ${titleEl.textContent}`);
    });
    // Boxes to tick have a label each, so theirs is a group's name.
    return el(f.several ? 'div' : 'label', { class: 'plugin-list-field' }, [
      el('span', { class: 'muted text-xs' }, f.label + (f.required ? ' *' : '')),
      ctrl,
      helpFor(ctrl, f.description),
    ]);
  });
  const testBtn = x.testable && !locked ? el('button', {
    class: 'btn btn-xs',
    type: 'button',
    onclick: async () => {
      testBtn.disabled = true;
      statusEl.replaceChildren(el('span', { class: 'muted text-xs' }, 'Testing…'));
      try {
        const res = await api.testPluginSetting(p.id, x.id, listPayloadEntry(fields, item, false), item.keepIndex);
        statusEl.replaceChildren(el('span', { class: 'tag text-xs ' + (res.ok ? 'ok' : 'warn') }, res.message || (res.ok ? 'OK' : 'Failed')));
      } catch (err) {
        statusEl.replaceChildren(el('span', { class: 'tag warn text-xs' }, String(err.message || err)));
      } finally {
        testBtn.disabled = false;
      }
    },
  }, 'Test') : null;
  const removeBtn = !locked ? el('button', {
    class: 'icon-btn home-chrome-btn danger',
    type: 'button',
    title: 'Remove entry',
    'aria-label': `Remove ${titleEl.textContent}`,
    onclick: () => { list.entries.splice(idx, 1); list.redraw(); list.focus(idx); list.changed(); },
  }, '✕') : null;
  return el('div', { class: 'plugin-list-entry', role: 'group', 'aria-label': `${x.label}, entry ${idx + 1}` }, [
    el('div', { class: 'plugin-list-entry-head' }, [
      titleEl,
      el('div', { class: 'flex gap-6 items-center' }, [testBtn, removeBtn]),
    ]),
    el('div', { class: 'plugin-list-fields' }, fieldNodes),
    statusEl,
  ]);
}

/** A list setting's editor: its entries, Add and Clear all. Answers its
 *  nodes and its editor for collectSettings. */
function listSetting(p, x, { locked, secrets, save, changed }) {
  const fields = Array.isArray(x.fields) ? x.fields : [];
  const secretBlocked = fields.some((f) => f.kind === 'secret') && !secrets;
  const listWrap = el('div', { class: 'plugin-list-entries' });
  const list = {
    x, fields, locked, secrets, dirty: false,
    entries: (Array.isArray(x.value) ? x.value : []).map((row, idx) => ({
      keepIndex: idx,
      secrets: Array.isArray(row.__secrets) ? row.__secrets : [],
      data: Object.fromEntries(Object.entries(row || {}).filter(([k]) => !k.startsWith('__'))),
      unreadable: new Set(),
    })),
    redraw: () => listWrap.replaceChildren(...(list.entries.length
      ? list.entries.map((item, idx) => listEntry(p, list, item, idx))
      : [el('div', { class: 'muted text-xs py-4' }, 'No entries.')])),
    changed: () => { list.dirty = true; changed(); },
    // After one is removed, on the one now in its place, or Add.
    focus: (idx) => (listWrap.querySelectorAll('.plugin-list-entry .danger')[Math.min(idx, list.entries.length - 1)] || add).focus(),
  };
  list.redraw();
  const add = el('button', {
    class: 'btn btn-xs',
    type: 'button',
    'aria-label': `+ Add entry to ${x.label}`,
    onclick: () => {
      list.entries.push({ keepIndex: null, secrets: [], data: {}, unreadable: new Set() });
      list.redraw();
      const first = listWrap.lastElementChild.querySelector(':is(.field-input, .setting-choice input):not([disabled])');
      if (first) first.focus();
      list.changed();
    },
  }, '+ Add entry');
  const editor = {
    isDirty: () => list.dirty,
    locked: locked || secretBlocked,
    value: () => list.entries.map((item, n) => listPayloadEntry(fields, item, true, `${x.label}, entry ${n + 1}: `)),
  };
  const nodes = [
    listWrap,
    !locked && !secretBlocked ? el('div', { class: 'flex gap-6 mt-6' }, [
      add,
      x.stored ? el('button', { class: 'btn btn-xs', type: 'button', 'aria-label': `Clear all of ${x.label}`, onclick: () => save({ [x.id]: null }) }, 'Clear all') : null,
    ]) : null,
  ];
  return { nodes, editor, secretBlocked };
}

/** One setting's row: its label and where its value comes from, its input
 *  (or list editor), and what it's for. Its input goes in `form.inputs`, a
 *  list's editor in `form.lists`. */
function settingRow(p, x, view, form) {
  const locked = x.source === 'env';
  const isMissing = settingMissing(x, view.settings);
  const tone = isMissing ? ' warn' : x.source === 'missing' || x.source === 'invalid' || x.source === 'env' ? '' : ' ok';
  const sourceLabel = x.source ? SOURCE[x.source] || x.source : isMissing ? SOURCE.missing : null;
  const head = el('div', { class: 'plugin-setting-head' }, [
    el('span', {}, x.label + (x.required || x.required_group ? ' *' : '')),
    sourceLabel ? el('span', { class: 'tag' + tone, title: x.env }, sourceLabel) : null,
  ]);
  // What it's for, then where else it's set: its environment variable.
  const notes = (input, secretBlocked) => [
    helpFor(input, x.description),
    el('div', { class: 'muted text-xs' }, locked
      ? ['Set by ', el('code', {}, x.env), ' where the plugin runs: change it there.']
      : ['Environment variable: ', el('code', {}, x.env)]),
    secretBlocked ? el('div', { class: 'muted text-xs' }, "The server can't keep secrets yet: set PALANTARR_SECRET_KEY on it.") : null,
  ];
  const row = (kids) => el('div', { class: 'plugin-setting' + (isMissing ? ' is-missing' : '') }, [head, ...kids]);
  if (x.kind === 'list') {
    const { nodes, editor, secretBlocked } = listSetting(p, x, { locked, secrets: view.secrets, save: form.save, changed: form.changed });
    form.lists.set(x.id, editor);
    return row([...nodes, ...notes(null, secretBlocked)]);
  }
  const shown = startingValue(x);
  const input = settingInput(x, {
    types: allTypes(),
    value: shown,
    disabled: locked || (x.kind === 'secret' && !view.secrets),
    placeholder: placeholder(x, x.stored, 'Set: type to replace'),
  });
  input.setAttribute('aria-label', x.label);
  if (x.required) input.setAttribute('aria-required', 'true');
  if (isMissing) input.setAttribute('aria-invalid', 'true');
  input.addEventListener(input.tagName === 'SELECT' ? 'change' : 'input', () => form.changed());
  form.inputs.set(x.id, { input, x, shown });
  return row([
    input,
    ...notes(input, x.kind === 'secret' && !view.secrets),
    x.kind === 'secret' && x.stored && !locked
      ? el('button', { class: 'btn btn-xs', type: 'button', 'aria-label': `Clear ${x.label}`, onclick: () => form.save({ [x.id]: null }) }, 'Clear')
      : null,
  ]);
}

/** What's changed in the form: each input whose value isn't what it
 *  started as (a secret when typed), each list edited. Throws for a field
 *  that isn't of its kind (a number that isn't one), so nothing is saved. */
function collectSettings(form) {
  const values = {};
  for (const [id, { input, x, shown }] of form.inputs) {
    if (input.disabled) continue;
    const v = input.value.trim();
    if (x.kind === 'secret') { if (v) values[id] = v; continue; }
    const unreadable = !!(input.validity && input.validity.badInput);
    const current = shown == null ? '' : String(shown);
    if (v === current && !unreadable) continue;
    const { value, error } = fieldValue(x, v, unreadable);
    if (error) throw new FieldError(error, input);
    values[id] = value;
  }
  for (const [id, ed] of form.lists) {
    if (ed.locked || !ed.isDirty()) continue;
    const arr = ed.value();
    values[id] = arr.length ? arr : null;
  }
  return values;
}

/** Whose `p`'s upstream account is, as its settings say (`account`). */
function whoseAccount(p, account) {
  const known = can('manage_users')
    ? api.users().then(({ users, expected }) => [...users, ...expected].map((u) => u.id))
    : Promise.resolve([]);
  return accountPanel(p.name, account, {
    save: (user) => api.savePluginAccount(p.id, user),
    me: cache.me && cache.me.id,
    suggested: known.catch((e) => { console.error("Couldn't list the users to suggest:", e); return []; }),
    toast,
  });
}

/** An admin's form for a plugin's settings. A setting its environment sets
 *  is shown, not editable; a secret is shown only as set or not. A declared
 *  default is the starting value, stored only if changed. Required settings
 *  still missing are marked; with `setUp` (just installed), the first is
 *  focused. */
function pluginSettingsForm(p, { setUp = false } = {}) {
  const box = el('div', { class: 'plugin-settings' }, el('div', { class: 'muted' }, 'Loading settings…'));
  let account = null;
  const draw = (view) => {
    if (view.account && !account) account = whoseAccount(p, view.account);
    // Beside Save, and staying there: why the last save failed, or which
    // keys this one clears.
    const said = el('div', { class: 'notice', hidden: true, id: `settings-said-${p.id}` });
    const say = (text) => { said.textContent = text; said.hidden = !text; };
    const refuse = (e) => { say(notSaved(e)); toast(notSaved(e), true); };
    const form = {
      inputs: new Map(),
      lists: new Map(),
      changed: () => {
        let keys = [];
        // A field that can't be sent yet is said on saving.
        try { keys = forgotten(view.settings, collectSettings(form)); } catch (e) { if (!(e instanceof FieldError)) throw e; }
        say(keys.length ? `Saving this clears ${keys.join(', ')}: a key is never sent anywhere it wasn't given for. Type it again here to keep it.` : '');
      },
      save: async (values) => {
        try {
          const now = await api.savePluginSettings(p.id, values);
          draw({ ...now, settings: afterSave(now.settings, values) });
          toast(`${p.name}: saved. It takes the change up within a minute`);
        } catch (e) { refuse(e); }
      },
    };
    const missing = unmetNeeds(view.settings);
    box.replaceChildren(
      el('div', { class: 'group-head p-0 mt-18' }, 'Settings'),
      ...(missing.length ? [el('div', { class: 'notice', role: 'status' },
        `${p.name} needs ${missing.map((need) => need.map((x) => x.label).join(' or ')).join(', ')} before it can work.`)] : []),
      view.settings.some((x) => x.required || x.required_group) ? el('div', { class: 'muted text-xs' }, '* Needed before it can work') : '',
      ...view.settings.map((x) => settingRow(p, x, view, form)),
      said,
      el('button', { class: 'btn btn-primary mt-10', type: 'button', 'aria-describedby': said.id, onclick: () => {
        let values;
        try { values = collectSettings(form); } catch (e) {
          if (e.input) { e.input.setAttribute('aria-invalid', 'true'); e.input.focus(); }
          return refuse(e);
        }
        return Object.keys(values).length ? form.save(values) : toast('Nothing changed');
      } }, 'Save settings'),
      ...(account ? [account] : []),
    );
  };
  const load = () => api.pluginSettings(p.id).then((view) => {
    draw(view);
    if (!setUp) return;
    box.scrollIntoView({ block: 'start' });
    const first = ['.is-missing ', ''].map((of) => box.querySelector(`${of}:is(.field-input, .setting-choice input):not([disabled])`)).find(Boolean);
    if (first) first.focus();
  }).catch((e) => box.replaceChildren(failed("Couldn't load its settings", e, load)));
  load();
  return box;
}
