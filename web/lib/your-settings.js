// Your settings: the user's own (picture, theme, icons, start page,
// export and import), signing out, and for admins the users and groups.

import { api, getInstanceUrl, isDemo } from './api.js';
import { browseField, browseShown } from './browse.js';
import { ago, clear, el, failed, readOr, toast } from './dom.js';
import { notSaved } from './failures.js';
import {
  appScope, cache, can, drawFill, loadUserTheme, mySettings, pageHead, pluginName, refreshMediaTypes,
  reloadMySettings, saveUserTheme, themeOptions, updateMySettings,
} from '../app.js';
import { groupsPanel } from './groups.js';
import { myDataCard } from './my-data.js';
import { ownStorageCard } from './own-storage.js';
import { expectedPeople } from './invite.js';
import { AVATAR_PX, avatarEl, renderUserMenu, squareImage } from './menu.js';
import { TYPE_ICON_PX, saveBrowse, saveTypeIcon } from './nav.js';
import { afterAppRead, modal, settingsCard } from './settings.js';
import { typeIcon } from './item.js';
import { viewerOrderCard } from './viewer-order.js';

// ── Your settings: the signed-in user's own ───────────────────────────
export function showYourSettings() {
  // The ways to open items, then plugins' sections.
  const sectionCards = () => {
    const scope = appScope();
    return [
      viewerOrderCard(settingsCard),
      ...scope.fills('settings.section').map((f) => settingsCard(`${f.label} · ${pluginName(f.plugin)}`, drawFill(f, scope))),
    ];
  };
  const read = cache.plugins.length || cache.contributions.fills.length;
  modal('Your settings', (close) => [
    yourSettingsCard(settingsCard, close),
    myDataCard(settingsCard),
    ownStorageCard(settingsCard),
    ...(read ? sectionCards() : [afterAppRead(['plugins', 'contributions'], sectionCards)]),
    signOutCard(),
  ]);
}

/** Signing out, where a login is in front of the server. */
function signOutCard() {
  if (isDemo() || !cache.me || !cache.me.signed_in) return null;
  return settingsCard('Sign out',
    el('p', { class: 'muted' }, `Signed in as ${cache.me.id}.`),
    el('a', { class: 'btn', href: getInstanceUrl() + '/oauth2/sign_out?rd=%2F' }, 'Sign out'));
}

// ── Users (admins) ────────────────────────────────────────────────────
export async function renderUsers() {
  await refreshMediaTypes();
  const wrap = el('div', {});
  wrap.appendChild(pageHead('Users', 'Everyone who has signed in, and their groups'));
  const body = el('div', { class: 'page-body' });
  wrap.appendChild(body);
  if (isDemo() || !can('manage_users')) {
    body.appendChild(el('div', { class: 'card' }, [el('h2', {}, 'Admins only'), el('p', { class: 'muted' }, 'Only an admin sees and changes users.')]));
    return wrap;
  }
  body.appendChild(usersSection());
  return wrap;
}

// The signed-in user's own settings, kept by the server: the page the app
// opens on, and the whole lot as a file (export and import).
const START_PAGES = [['', 'Where I left off'], ['home', 'Home'], ['plugins', 'Plugins'], ['doctor', 'Doctor']];

/** The page the app opens on, saved as it's changed. */
function startPageSelect() {
  const start = el('select', { class: 'field-input' },
    START_PAGES.map(([value, label]) => el('option', { value }, label)));
  readOr('your settings', mySettings(), {}).then((s) => { start.value = (s && s.start_page) || ''; });
  start.addEventListener('change', async () => {
    try {
      await updateMySettings((s) => { if (start.value) s.start_page = start.value; else delete s.start_page; });
      toast('Saved');
    } catch (e) { toast(notSaved(e), true); }
  });
  return start;
}

/** Their theme, saved as it's changed. */
function themeSelect() {
  const theme = el('select', { class: 'field-input' }, [
    el('option', { value: '' }, 'Instance default'),
    ...themeOptions().map(([value, label]) => el('option', { value }, label)),
  ]);
  loadUserTheme().then((t) => { theme.value = t || ''; });
  theme.addEventListener('change', async () => {
    try {
      await saveUserTheme(theme.value);
      toast('Theme saved');
    } catch (e) { toast(notSaved(e), true); }
  });
  return theme;
}

/** Export and import of their settings as a file; an import `close`s the
 *  modal. */
function settingsFileControls(close) {
  const replace = el('input', { type: 'checkbox' });
  const file = el('input', {
    type: 'file', accept: '.json,application/json', hidden: true,
    onchange: async (e) => {
      const f = e.target.files[0];
      e.target.value = '';
      if (!f) return;
      try {
        let bundle;
        try { bundle = JSON.parse(await f.text()); } catch { throw new Error('not a palantarr settings file'); }
        const r = await api.importSettings(bundle, replace.checked);
        toast(`Imported ${r.settings} setting${r.settings === 1 ? '' : 's'} (${r.replaced ? 'replaced' : 'merged'})`);
        close();
        await reloadMySettings();
      } catch (err) { toast('Import failed: ' + (err.message || err), true); }
    },
  });
  const exportFile = async () => {
    try {
      const bundle = await api.exportSettings();
      const url = URL.createObjectURL(new Blob([JSON.stringify(bundle, null, 2) + '\n'], { type: 'application/json' }));
      const a = el('a', { href: url, download: 'palantarr-settings.json' });
      document.body.appendChild(a); a.click(); a.remove();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
    } catch (err) { toast('Export failed: ' + (err.message || err), true); }
  };
  return [
    el('p', { class: 'muted' }, 'Back up your settings or move them to another server, as a file. No secrets are in it.'),
    el('label', { class: 'flex gap-8 items-center my-8' }, [
      replace, el('span', { class: 'muted' }, 'On import, replace them all (otherwise add only what you lack)'),
    ]),
    el('div', { class: 'flex gap-8' }, [
      el('button', { class: 'btn btn-primary', onclick: exportFile }, 'Export'),
      el('button', { class: 'btn', onclick: () => file.click() }, 'Import…'),
      file,
    ]),
  ];
}

/** Their picture: an image they choose, cut to a small square here and kept
 *  in their settings, over the login's (shown while they have none). */
function pictureField() {
  const preview = el('span', {});
  let me = null;
  const showPreview = (s) => clear(preview).appendChild(avatarEl(s, 40, me));
  Promise.all([api.me().catch((e) => { console.warn('your login, for its picture:', e); return null; }), readOr('your picture', mySettings(), {})])
    .then(([m, s]) => { me = m; showPreview(s); });
  const setPicture = async (dataUrl) => {
    try {
      const s = await updateMySettings((s) => { if (dataUrl) s.avatar = dataUrl; else delete s.avatar; });
      showPreview(s);
      renderUserMenu();
      toast(dataUrl ? 'Picture saved' : 'Picture removed');
    } catch (e) { toast(notSaved(e), true); }
  };
  const picture = el('input', {
    type: 'file', accept: 'image/*', hidden: true,
    onchange: async (e) => {
      const f = e.target.files[0];
      e.target.value = '';
      if (!f) return;
      try { await setPicture(await squareImage(f, AVATAR_PX)); } catch (err) { toast('Not a picture this browser can read: ' + (err.message || err), true); }
    },
  });
  return el('div', { class: 'field flex gap-10 items-center mb-10' }, [
    preview,
    el('button', { class: 'btn', onclick: () => picture.click() }, 'Choose a picture…'),
    el('button', { class: 'btn', onclick: () => setPicture(null) }, 'Remove'),
    picture,
  ]);
}

/** An icon of their own per media type, over the plugin's. */
function typeIconList() {
  const typeIcons = el('div', { class: 'type-icon-list' });
  const drawTypeIcons = () => typeIcons.replaceChildren(...cache.mediaTypes.map((t) => {
    const chooser = el('input', {
      type: 'file', accept: 'image/*', hidden: true,
      onchange: async (e) => {
        const file = e.target.files[0];
        e.target.value = '';
        if (!file) return;
        try {
          await saveTypeIcon(t.id, await squareImage(file, TYPE_ICON_PX));
          drawTypeIcons();
          toast(`Icon set for ${t.name}`);
        } catch (err) { toast(notSaved(err), true); }
      },
    });
    const own = cache.typeIcons && cache.typeIcons[t.id];
    return el('div', { class: 'flex gap-8 items-center my-4' }, [
      typeIcon(t.id),
      el('span', { class: 'flex-1' }, t.name),
      el('button', { class: 'btn', onclick: () => chooser.click() }, 'Choose…'),
      own ? el('button', {
        class: 'btn',
        onclick: async () => {
          try { await saveTypeIcon(t.id, null); drawTypeIcons(); toast(`${t.name}: the plugin's icon again`); } catch (err) { toast(notSaved(err), true); }
        },
      }, 'Reset') : null,
      chooser,
    ]);
  }));
  drawTypeIcons();
  return typeIcons;
}

/** Which libraries have their values in the sidebar, of those browsed by a
 *  field; null, none is. */
function browseChoices() {
  const types = cache.mediaTypes.filter(browseField);
  if (!types.length) return null;
  return el('div', { class: 'field' }, [
    el('span', { class: 'muted' }, 'Listed under each library in the sidebar'),
    ...types.map((t) => {
      const pick = el('input', {
        type: 'checkbox',
        checked: browseShown(cache.browse, t.id),
        onchange: async () => {
          try { await saveBrowse(t.id, pick.checked); } catch (err) {
            pick.checked = !pick.checked;
            toast(notSaved(err), true);
          }
        },
      });
      return el('label', { class: 'flex gap-8 items-center my-4' }, [pick, typeIcon(t.id), `${t.name}: ${browseField(t).label}`]);
    }),
  ]);
}

function yourSettingsCard(card, close) {
  const kept = !isDemo() && can('own_settings');
  return card('Your settings',
    isDemo() ? null : pictureField(),
    el('label', { class: 'field' }, [el('span', { class: 'muted' }, 'Open on'), startPageSelect()]),
    el('label', { class: 'field' }, [el('span', { class: 'muted' }, 'Theme'), themeSelect()]),
    cache.mediaTypes.length ? el('div', { class: 'field' }, [el('span', { class: 'muted' }, 'Icons for media types (yours, over the plugins\')'), typeIconList()]) : null,
    browseChoices(),
    !isDemo() && !can('own_settings') ? el('p', { class: 'muted' }, 'As a guest, your settings last until you close this tab.') : null,
    ...(kept ? settingsFileControls(close) : []));
}

/** Everyone seen, and their groups, for an admin to change. */
function usersSection() {
  const box = el('div', {}, el('div', { class: 'muted' }, 'Loading the users and groups…'));
  const load = () => api.users().then(({ users = [], groups = [] }) => {
    let panel = groupsPanel(groups, users, can, load);
    const rows = users.map((u) => {
      const pick = el('select', { class: 'view-select', disabled: u.locked, title: u.locked ? 'An admin by the deployment (PALANTARR_ADMINS)' : '' },
        groups.map((g) => el('option', { value: g.id, selected: g.id === u.group }, g.label)));
      pick.addEventListener('change', async () => {
        try {
          await api.setGroup(u.id, pick.value);
          u.group = pick.value;
          const counted = groupsPanel(groups, users, can, load);
          panel.replaceWith(counted);
          panel = counted;
          toast(`${u.name}: ${pick.selectedOptions[0].textContent}`);
        } catch (e) {
          pick.value = u.group;
          toast('Not changed: ' + (e.message || e), true);
        }
      });
      return el('div', { class: 'row' }, [
        el('span', { class: 'row-title' }, u.name),
        el('span', { class: 'row-sub' }, `${u.id} · last seen ${ago(u.last_seen)}${u.how === 'first' ? ' · admin as the first to sign in' : ''}`),
        el('span', { class: 'row-meta' }, pick),
      ]);
    });
    box.replaceChildren(el('div', { class: 'rows' }, rows), panel);
  }).catch((e) => box.replaceChildren(failed('Couldn\'t load the users and groups', e, load)));
  load();
  return el('div', {}, [
    box,
    el('h3', { class: 'mt-14' }, 'Not signed in yet'),
    el('p', { class: 'muted text-sm' }, 'Who should start in another group than User, by the email they sign in with. It lets nobody in: your login does.'),
    expectedPeople('user'),
  ]);
}
