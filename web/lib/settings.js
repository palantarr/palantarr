// Settings: this window's (what this device is) and, for admins, this
// installation's: branding, frontends, providers and plugins' grants.

import {
  api, brandingLogoUrl, chooseServer, exitDemo, getInstanceUrl, isDemo, isDesktop, onShellHome, openServer, setInstanceUrl, shellHome,
} from './api.js';
import { refusedAt, uncheckedNotice } from './certificate.js';
import { probeServer, readDevice } from './device.js';
import { runHere } from './followed.js';
import { keep as keepSetup } from './setup-flow.js';
import { forItsAdmin, signIn } from './sign-in.js';
import { syncLine } from './sync.js';
import { frontendsCard } from './frontends.js';
import { keptPanel } from './keep.js';
import { takenPanel } from './taken.js';
import { chooseLarge } from './large.js';
import { mediaAddressCard } from './media-address-card.js';
import { el, failed, permissionLabel, refill, toast } from './dom.js';
import { notSaved } from './failures.js';
import {
  badgeSync, BOOT_VERSION, ENV, LOGO_ANIMATIONS, appRead, applyBranding, applyTheme, brandName, cache, can, refreshMediaTypes, themeOptions,
} from '../app.js';
import { openDocsModal } from './docs.js';
import { openModal } from './modal.js';
import { isPinned, programControl } from './program-grant.js';

// ── Settings: this window, and this installation ──────────────────────
/** A dialog with `title` and cards (`cards(close)`), one per title;
 *  returns a function that closes it. */
export function modal(title, cards) {
  let close = () => {};
  const shut = () => close();
  close = openModal(title, el('div', { class: 'settings-modal' }, [
    el('div', { class: 'settings-head' }, [
      el('h2', { class: 'modal-title' }, title),
      el('button', { class: 'icon-btn', title: 'Close', 'aria-label': 'Close', onclick: shut }, '✕'),
    ]),
    el('div', { class: 'settings-body mt-14' }, cards(shut).filter(Boolean)),
  ]));
  return shut;
}
export const settingsCard = (title, ...kids) => el('div', { class: 'card mb-12', 'data-region': 'card' }, [el('h2', {}, title), ...kids]);

/** Cards that need the app's first reads (`needs`, by their names in
 *  refreshMediaTypes): "Loading…" until they're in, then `build()`'s cards.
 *  One that failed is logged and shown, with a Retry that reads again. */
export function afterAppRead(needs, build) {
  const slot = el('div', {});
  const loading = () => slot.replaceChildren(el('div', { class: 'muted text-sm mb-12' }, 'Loading…'));
  const fill = (reading) => reading.then((failed) => {
    const missing = (failed || []).filter((n) => needs.includes(n));
    if (missing.length) throw new Error(`couldn't load ${missing.join(', ')} from the server`);
    if (slot.isConnected) slot.replaceWith(...build().filter(Boolean));
  }).catch((err) => {
    console.error('Settings: the app\'s reads failed', err);
    slot.replaceChildren(el('div', { class: 'notice mb-12' }, [
      el('span', {}, `Some settings didn't load: ${(err && err.message) || err}. `),
      el('button', { class: 'btn btn-xs', type: 'button', onclick: () => { loading(); fill(refreshMediaTypes()); } }, 'Retry'),
    ]));
  });
  loading();
  fill(appRead());
  return slot;
}

/** Inside the app: what this device is, and to change it. On a server's
 *  page, only which that is. */
function shellServerCard() {
  if (!onShellHome()) {
    return settingsCard('This device',
      el('p', { class: 'muted' }, `This window shows ${location.origin}.`),
      el('button', { class: 'btn', onclick: chooseServer }, 'Switch server'),
      largeToggle());
  }
  const slot = el('div', {});
  const fill = () => {
    slot.replaceChildren(el('p', { class: 'muted' }, 'Reading what this device is…'));
    readDevice().then((device) => slot.replaceChildren(...deviceNow(device)), (err) => {
      console.error('Settings: the app didn\'t say what this device is', err);
      slot.replaceChildren(el('div', { class: 'notice' }, [
        el('span', {}, `The app didn't say what this device is: ${err.message}. `),
        el('button', { class: 'btn btn-xs', type: 'button', onclick: fill }, 'Retry'),
      ]));
    });
  };
  fill();
  return settingsCard('This device', slot, largeToggle());
}

/** How a device keeping a copy of its server is syncing, with a pass at
 *  once (Retry, or Sync now), signing in again where the server wants it,
 *  and its server's own page. */
function syncPanel({ server, trust, profile }) {
  const line = el('div', { class: 'server-status' });
  const show = (tone, text, button) => refill(line, el('span', { class: 'doctor-dot ' + tone }), el('span', {}, text + ' '), ...(button ? [button] : []));
  const again = () => signIn(server, trust, line).then((done) => { if (done) run(lookNow, 'Signed in. Syncing…'); }, (err) => {
    if (err.notOffered) {
      show('red', `${new URL(server).host} no longer lets the app sign in by itself, so this copy gets nothing new and sends nothing. What's kept here stays; to go on there, open its own page.`);
      line.append(forItsAdmin());
      return;
    }
    console.error(`Couldn't sign in to ${server}`, err);
    show('red', `Couldn't sign in: ${err.message}.`, el('button', { class: 'btn btn-xs', type: 'button', onclick: again }, 'Try again'));
  });
  const taken = takenPanel({ changed: refreshMediaTypes });
  // Not in step for its certificate: setup asks of it, saying what changed.
  const askOfCertificate = () => probeServer(server, trust || {}).then(({ answer, shown }) => {
    if (answer !== 'certificate' || !line.isConnected) return;
    const look = () => { keepSetup(refusedAt({ server, profile, trust }, shown)); chooseServer(); };
    show('red', "Its certificate isn't trusted, so this copy isn't in step.", el('button', { class: 'btn btn-xs', type: 'button', onclick: look }, 'Look at it'));
  }, (err) => console.error(`Couldn't look at ${server}'s certificate`, err)); // told: the sync's own error is shown
  const lookNow = () => api.syncNow({ look: true });
  const run = (call, what) => {
    show('unknown', what, null);
    call().then((s) => {
      badgeSync(s);
      // What it said of the server may be over: signed in again, say.
      if (call === lookNow) taken.again();
      const { tone, text } = syncLine(s);
      if (s.sign_in) return show(tone, text, el('button', { class: 'btn btn-xs', type: 'button', onclick: again }, 'Sign in'));
      show(tone, text, el('button', { class: 'btn btn-xs', type: 'button', onclick: () => run(lookNow, 'Syncing…') }, s.error ? 'Retry' : 'Sync now'));
      return s.error ? askOfCertificate() : undefined;
    }, (err) => {
      console.error('Settings: the sync\'s status couldn\'t be read', err);
      show('red', `The sync's status couldn't be read: ${err.message}.`, el('button', { class: 'btn btn-xs', type: 'button', onclick: () => run(api.syncStatus, 'Reading how the sync goes…') }, 'Retry'));
    });
  };
  run(api.syncStatus, 'Reading how the sync goes…');
  return el('div', { class: 'mb-12' }, [
    line,
    taken,
    el('button', { class: 'btn btn-xs', type: 'button', onclick: () => openServer(server, { trust }) }, `Open ${server}'s page`),
    keptPanel(),
  ]);
}

/** What this device is, in a line, with its copy's state and a way to
 *  change it (the app's setup, asked again). */
function deviceNow(device) {
  const copying = device.mode === 'client' && device.keep_copy;
  const now = device.mode === 'server' ? 'This device is the server: everything stays in this app.'
    : copying ? `A copy of ${device.server} is kept on this device.` : `It connects to ${device.server || 'no server yet'}.`;
  return [
    el('p', {}, now),
    uncheckedNotice(device.trust, () => new URL(device.server).host),
    device.problem ? el('p', { class: 'notice' }, device.problem) : null,
    copying && device.local ? syncPanel(device) : null,
    el('button', { class: 'btn', type: 'button', onclick: chooseServer }, 'Change…'),
  ].filter(Boolean);
}

/** Large controls on this device, on or off. */
function largeToggle() {
  const box = el('input', { type: 'checkbox', checked: document.documentElement.classList.contains('large') });
  box.addEventListener('change', () => chooseLarge(box.checked));
  return el('label', { class: 'flex gap-8 items-center mt-12' }, [box, el('span', {}, 'Larger text and buttons on this device')]);
}

/** What this device is and does, alone: for a frontend, whose user may not
 *  see the rest of the settings. */
export const showThisDevice = () => modal('This device', () => [shellServerCard()]);

export function showSettings() {
  const server = el('input', { type: 'url', class: 'field-input', value: getInstanceUrl(), placeholder: isDesktop() ? 'https://palantarr.example' : 'Blank: this server' });
  const status = el('div', { class: 'server-status' });
  let last = null;
  const test = async () => {
    const url = server.value.trim().replace(/\/+$/, '');
    status.replaceChildren(el('span', { class: 'doctor-dot unknown' }), el('span', { class: 'muted' }, 'Checking…'));
    last = await checkServer(url);
    if ((server.value.trim().replace(/\/+$/, '')) !== url) return; // typed on since
    status.replaceChildren(el('span', { class: 'doctor-dot ' + last.tone }), el('span', {}, last.text));
  };
  let timer = null;
  server.addEventListener('input', () => { clearTimeout(timer); timer = setTimeout(test, 500); });
  const save = () => {
    if (last && last.tone === 'red' && !confirm(`${last.text}\n\nSave it anyway? (It may be down for now.)`)) return;
    setInstanceUrl(server.value);
    location.reload();
  };
  const adminCards = () => (!isDemo() && can('manage_plugins')
    ? [brandingCard(settingsCard), frontendsCard(settingsCard), afterAppRead(['media types'], () => [mediaAddressCard(settingsCard, cache.mediaTypes)]), afterAppRead(['plugins'], () => [providersCard(settingsCard)]), interPluginGrantsCard(settingsCard)]
    : []);
  modal('Settings', (close) => [
    shellHome() ? shellServerCard() : settingsCard('Server',
      el('p', { class: 'muted' }, `The ${brandName()} server this window talks to.`),
      el('div', { class: 'flex gap-8' }, [server, el('button', { class: 'btn btn-primary', onclick: save }, 'Save')]),
      status),
    ...(isDemo() || cache.me ? adminCards() : [afterAppRead(['who you are'], adminCards)]),
    isDemo() ? settingsCard('Demo', el('p', { class: 'muted' }, 'You are looking at sample data.'),
      el('button', { class: 'btn', onclick: exitDemo }, 'Leave the demo')) : null,
    settingsCard('About',
      el('p', { class: 'muted' }, `${brandName()} ${ENV.version || 'local build'} · MIT or Apache-2.0`),
      el('button', { class: 'btn', onclick: () => { close(); openDocsModal(); } }, 'Documentation')),
  ]);
  test();
  server.focus();
}

/** The branding card's logo: a preview, upload and reset (unless the
 *  environment locks it), and the logo animation, which only the default
 *  logo has. `logo.pending` is undefined while unchanged, '' to clear, or
 *  the uploaded data: URL; `logo.custom` whether a custom logo shows. */
function logoControls(b) {
  const logo = { pending: undefined, custom: !!b.has_custom_logo };
  const preview = el('img', {
    src: b.has_custom_logo && b.logo_url ? brandingLogoUrl(b.logo_url) : 'assets/logo.svg',
    alt: b.app_name || 'palantarr',
    class: 'logo-preview',
  });
  logo.anim = el('select', { class: 'field-input' },
    LOGO_ANIMATIONS.map(([val, label]) => el('option', { value: val, selected: (b.stored_logo_animation || 'hover') === val }, label)));
  const animField = el('label', { class: 'field' }, [el('span', { class: 'muted' }, 'Logo animation'), logo.anim]);
  const animHiddenNote = el('p', { class: 'muted text-xs m-0 mt-4 mb-8' }, 'Logo animation is only available when using the default palantarr logo.');
  const show = (src, custom, pending) => {
    preview.src = src;
    logo.custom = custom;
    logo.pending = pending;
    animField.hidden = custom;
    logo.anim.disabled = custom;
    animHiddenNote.hidden = !custom;
  };
  show(preview.src, logo.custom, undefined);
  const fileInput = el('input', {
    type: 'file',
    accept: 'image/png,image/webp,image/svg+xml',
    hidden: true,
    onchange: async (e) => {
      const f = e.target.files[0];
      e.target.value = '';
      if (!f) return;
      if (f.size > 256 * 1024) {
        toast('Logo must be 256 KiB or smaller', true);
        return;
      }
      const reader = new FileReader();
      reader.onload = () => { const url = String(reader.result || ''); show(url, true, url); };
      reader.readAsDataURL(f);
    },
  });
  logo.elements = [
    el('div', { class: 'field flex gap-10 items-center my-8' }, [
      preview,
      el('button', { type: 'button', class: 'btn', disabled: b.logo_locked ? '' : null, onclick: () => fileInput.click() }, 'Upload logo…'),
      el('button', {
        type: 'button',
        class: 'btn',
        disabled: b.logo_locked ? '' : null,
        onclick: () => show('assets/logo.svg', false, ''),
      }, 'Reset logo'),
      fileInput,
    ]),
    b.logo_locked ? el('p', { class: 'muted text-xs m-0 mb-8' }, 'Logo is locked by PALANTARR_APP_LOGO.') : null,
    animField,
    animHiddenNote,
  ];
  return logo;
}

/** The branding card's form for branding `b`; saved, it's drawn again by
 *  `redraw`. */
function brandingForm(b, redraw) {
  const nameInput = el('input', {
    type: 'text',
    class: 'field-input',
    maxlength: '64',
    value: b.app_name === 'palantarr' && !b.app_name_locked ? '' : (b.app_name || ''),
    placeholder: 'palantarr',
    disabled: b.app_name_locked ? '' : null,
    title: b.app_name_locked ? 'Locked by PALANTARR_APP_NAME' : '',
  });
  const logo = logoControls(b);
  const themeSelect = el('select', { class: 'field-input' },
    themeOptions().map(([val, label]) => el('option', { value: val, selected: (b.default_theme || 'system') === val }, label)));
  const saveBtn = el('button', {
    type: 'button',
    class: 'btn btn-primary',
    onclick: async () => {
      saveBtn.disabled = true;
      try {
        const payload = {
          default_theme: themeSelect.value === 'system' ? '' : themeSelect.value,
        };
        if (!b.app_name_locked) payload.app_name = nameInput.value.trim();
        if (!b.logo_locked) {
          if (logo.pending === '') payload.clear_logo = true;
          else if (typeof logo.pending === 'string') payload.logo_data_url = logo.pending;
        }
        if (!logo.custom) payload.logo_animation = logo.anim.value;
        const updated = await api.saveBranding(payload);
        applyBranding(updated);
        applyTheme(cache.userTheme);
        toast('Branding saved');
        redraw(updated);
      } catch (err) {
        toast(notSaved(err), true);
      } finally {
        saveBtn.disabled = false;
      }
    },
  }, 'Save branding');
  return [
    el('p', { class: 'muted mt-0' }, 'Customise the instance name, logo, and default theme. Clearing a field restores the default.'),
    el('label', { class: 'field' }, [
      el('span', { class: 'muted' }, b.app_name_locked ? 'Instance name (env-locked)' : 'Instance name'),
      nameInput,
    ]),
    ...logo.elements,
    el('label', { class: 'field' }, [el('span', { class: 'muted' }, 'Default theme'), themeSelect]),
    el('div', { class: 'mt-10' }, saveBtn),
  ];
}

/** Admin card for whitelabeling (instance name, custom logo, default logo animation, default theme). */
function brandingCard(card) {
  const box = el('div', {}, el('div', { class: 'muted text-sm' }, 'Loading branding…'));
  const render = (b) => box.replaceChildren(...brandingForm(b, render).filter(Boolean));
  const load = () => api.branding().then(render).catch((e) => box.replaceChildren(failed("Couldn't load the branding", e, load)));
  load();
  return card('Branding', box);
}

/** Admin card: each service a live plugin offers, its providers best
 *  first, each switched on or off. */
function providersCard(card) {
  const services = [...new Set(runHere(cache.plugins).flatMap((p) => (p.offers || []).map((o) => o.capability)))].sort();
  const box = el('div', {}, services.length
    ? [el('p', { class: 'muted mt-0' }, 'Best first. One switched off is never asked; plugins not placed here follow their own order. A new plugin starts off unless the deployment runs it or palantarr installed it.'),
      ...services.map(providerList)]
    : el('p', { class: 'muted m-0' }, 'No service has a live provider.'));
  return card('Providers', box);
}

/** One service's providers, reorderable and switchable. */
function providerList(service) {
  const box = el('div', { class: 'rows' }, el('div', { class: 'muted text-sm' }, 'Loading…'));
  let list = [];
  const persist = async () => {
    try {
      list = await api.saveProviders(service, list.map((p) => ({ plugin: p.plugin, enabled: !!p.enabled })));
      draw();
      toast(`${service}: order saved`);
    } catch (e) {
      toast(notSaved(e), true);
    }
  };
  const draw = () => box.replaceChildren(...list.map((p, idx) => {
    const check = el('input', { type: 'checkbox', 'aria-label': `${service}: use ${p.name}` });
    check.checked = !!p.enabled;
    check.addEventListener('change', () => { p.enabled = check.checked; persist(); });
    const move = (by, label, title) => el('button', {
      type: 'button', class: 'btn btn-xs', title, disabled: list[idx + by] ? null : '',
      onclick: () => { [list[idx + by], list[idx]] = [list[idx], list[idx + by]]; return persist(); },
    }, label);
    return el('div', { class: 'row static' }, [
      check,
      el('span', { class: 'row-title' }, p.name),
      el('span', { class: 'row-meta inline-flex gap-4' }, [move(-1, '↑', 'Move up'), move(1, '↓', 'Move down')]),
    ]);
  }));
  const load = () => api.providers(service).then((got) => { list = Array.isArray(got) ? got : []; draw(); })
    .catch((e) => box.replaceChildren(failed(`Couldn't load who offers ${service}`, e, load)));
  load();
  return el('details', { open: '' }, [el('summary', {}, service), box]);
}

/** Admin card: every plugin's permissions, each approved or not. */
function interPluginGrantsCard(card) {
  const box = el('div', {}, el('div', { class: 'muted text-sm' }, 'Loading inter-plugin grants…'));
  const load = async () => {
    try {
      const view = await api.brokerGrants();
      draw(view);
    } catch (e) {
      box.replaceChildren(failed("Couldn't load what plugins are allowed", e, load));
    }
  };
  const draw = (view) => {
    const grants = Array.isArray(view.grants) ? view.grants : [];
    const listNode = grants.length
      ? el('div', { class: 'rows mt-10' }, grants.map((g) => {
        const currentVal = g.approved === true ? 'allow' : g.approved === false ? 'deny' : 'ask';
        const pick = el('select', { class: 'view-select', 'aria-label': `${g.consumer_name}: ${permissionLabel(g.capability)}` }, [
          el('option', { value: 'ask', selected: currentVal === 'ask' }, 'Not approved yet'),
          el('option', { value: 'allow', selected: currentVal === 'allow' }, 'Approved'),
          el('option', { value: 'deny', selected: currentVal === 'deny' }, 'Denied'),
        ]);
        pick.addEventListener('change', async () => {
          const val = pick.value === 'allow' ? true : pick.value === 'deny' ? false : null;
          try {
            await api.setBrokerGrant(g.consumer, g.capability, val);
            toast(`${g.consumer_name} → ${g.capability}: ${pick.selectedOptions[0].textContent}`);
            await load();
          } catch (e) {
            toast(notSaved(e), true);
            await load();
          }
        });
        const meta = [
          permissionLabel(g.capability),
          g.media_types && g.media_types.length ? `types: ${g.media_types.join(', ')}` : null,
          g.required ? 'required' : null,
          g.mode === 'one' ? 'one answer' : null,
          isPinned(g) ? (g.path ? `at ${g.path}` : null)
            : g.providers && g.providers.length ? `offered by: ${g.providers.join(', ')}` : 'no live provider',
          g.reason || null,
        ].filter(Boolean).join(' · ');
        return el('div', { class: 'row static' }, [
          el('span', { class: 'tag ' + (g.effective_allowed ? 'ok' : 'warn') }, g.effective_allowed ? 'Allowed' : 'Blocked'),
          el('span', { class: 'row-title' }, g.consumer_name || g.consumer),
          el('span', { class: 'row-sub' }, meta),
          el('span', { class: 'row-meta' }, isPinned(g) ? programControl(g, view, load) : pick),
        ]);
      }))
      : el('p', { class: 'muted m-0 mt-10' }, 'No live plugin asks for any.');

    box.replaceChildren(
      el('p', { class: 'muted mt-0' },
        'What each plugin asks for: acting for you, the capabilities of other plugins it uses, and its own programs. It gets only what\'s approved.'),
      listNode,
    );
  };
  load();
  return card('Plugin permissions', box);
}

/** Whether `url` (blank: this server) is a palantarr server this window can
 *  use: { tone: green | amber | red | unknown, text }. */
async function checkServer(url) {
  if (isDemo()) return { tone: 'unknown', text: 'Demo: no server' };
  const { health, me, problem, status, message } = await api.probe(url || '');
  if (problem === 'signed-out') return { tone: 'amber', text: 'Reachable, but signed out: reload to sign in again' };
  if (problem === 'not-palantarr') return { tone: 'red', text: "It answers, but isn't a palantarr server" };
  if (problem === 'http') return { tone: 'red', text: `It answered HTTP ${status}` };
  if (problem === 'timeout') return { tone: 'red', text: 'No answer within 5 seconds' };
  if (problem) return { tone: 'red', text: `Can't reach it (${message}): the address, or the network` };
  const version = health.version || 'unknown';
  const who = me && me.name ? ` · ${me.signed_in ? 'signed in as ' + me.name : 'as ' + me.name}` : '';
  const app = BOOT_VERSION;
  if (app && version !== app) return { tone: 'amber', text: `Connected · palantarr ${version}, this app ${app}: reload to match${who}` };
  return { tone: 'green', text: `Connected · palantarr ${version}${who}` };
}
