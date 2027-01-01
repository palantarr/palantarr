// Groups, on the Users page: what each may do in plain words, and for who
// manages users, making, changing and removing their own. The server holds
// them to it all; this says what it will refuse before it does.

import { api } from './api.js';
import { confirmDialog } from './dialogs.js';
import { el, failed, toast } from './dom.js';
import { openModal } from './modal.js';

/** Each permission by its name, in the order shown: what it's called and
 *  what it lets someone do. */
export const PERMISSIONS = {
  browse: { label: 'Browse', what: 'See the library, calendar and search, and plugins\' screens.' },
  request: { label: 'Request', what: 'Ask for titles, and withdraw what they asked for.' },
  own_settings: { label: 'Keep settings', what: 'Their theme, start page and other settings are saved. Without it, they last until the tab is closed.' },
  keep_offline: { label: 'Keep offline', what: 'Keep a title on their device, inside the app, to open without the server. Also lets them open titles here.' },
  download_media: { label: 'Download', what: 'Save a title\'s files to take anywhere. Also lets them open titles here.' },
  approve_requests: { label: 'Approve requests', what: 'Approve or decline what anyone asked for.' },
  manage_plugins: { label: 'Manage plugins', what: 'Install, set up and remove plugins, and change this installation\'s settings.' },
  manage_users: { label: 'Manage users', what: 'Move people between groups and change the groups, giving no more than they may do themselves.' },
  run_fixes: { label: 'Run fixes', what: 'Run the Doctor\'s fixes and scheduled jobs.' },
};

const labelOf = (name) => (PERMISSIONS[name] ? PERMISSIONS[name].label : name.replace(/_/g, ' '));

/** Every permission the page knows, then any only `held` has (a newer server's). */
const known = (held) => [...new Set([...Object.keys(PERMISSIONS), ...held])];

/** What `group` may do, in words. */
export function mayDo(group) {
  const held = group.permissions || [];
  if (!held.length) return 'Nothing';
  if (Object.keys(PERMISSIONS).every((p) => held.includes(p))) return 'Everything';
  const words = known(held).filter((p) => held.includes(p)).map((p) => labelOf(p).toLowerCase()).join(', ');
  return words[0].toUpperCase() + words.slice(1);
}

/** The permissions to choose among for a group that has `held`, by someone
 *  who `holds(name)`: each on or off, and locked when it isn't theirs to
 *  give (one the group has may still be taken away). */
export const choices = (held, holds) => known(held).map((name) => ({
  name, on: held.includes(name), locked: !held.includes(name) && !holds(name),
}));

/** The labels of the groups `ids` among `groups`; one that's gone, its id. */
export const groupLabels = (ids, groups) => ids.map((id) => (groups.find((g) => g.id === id) || { label: id }).label).join(', ');

/** How many are in a group, in words. */
export const people = (n) => (n ? `${n} ${n === 1 ? 'person' : 'people'}` : 'nobody in it');

/** A checkbox per permission of `list` (see `choices`), each explained. */
function permissionBoxes(list) {
  const boxes = list.map((c) => ({ name: c.name, box: el('input', { type: 'checkbox', checked: c.on, disabled: c.locked }) }));
  const rows = list.map((c, i) => el('label', { class: 'flex items-start gap-8 mb-10' }, [
    boxes[i].box,
    el('div', {}, [
      el('div', { class: 'text-sm text-strong', text: labelOf(c.name) }),
      el('div', { class: 'muted text-xs', text: (PERMISSIONS[c.name] || { what: '' }).what }),
      c.locked ? el('div', { class: 'muted text-xs', text: 'You don\'t have this, so you can\'t give it.' }) : null,
    ]),
  ]));
  return { rows, chosen: () => boxes.filter((b) => b.box.checked).map((b) => b.name) };
}

/** The dialog to make a group, or change `group`; `done` once saved. */
function editGroup(group, holds, done) {
  const name = el('input', { class: 'field-input', type: 'text', maxlength: '60', value: group ? group.label : '', autofocus: '' });
  const { rows, chosen } = permissionBoxes(choices(group ? group.permissions : ['browse'], holds));
  const said = el('div', { role: 'alert' });
  let close = () => {};
  const save = async () => {
    saveBtn.disabled = true;
    said.replaceChildren(el('p', { class: 'muted text-sm', text: 'Saving…' }));
    try {
      const body = { label: name.value, permissions: chosen() };
      const saved = await (group ? api.changeGroup(group.id, body) : api.makeGroup(body));
      close();
      toast(`${saved.label}: saved`);
      done();
    } catch (e) {
      said.replaceChildren(failed('Not saved', e, save));
      saveBtn.disabled = false;
      saveBtn.scrollIntoView({ block: 'nearest' });
    }
  };
  const saveBtn = el('button', { class: 'btn btn-primary', type: 'submit' }, 'Save');
  const form = el('form', { onsubmit: (e) => { e.preventDefault(); return save(); } }, [
    el('label', { class: 'field' }, [el('span', {}, 'Name'), name]),
    el('p', { class: 'muted text-sm' }, 'Anyone in this group may:'),
    ...rows,
    said,
    el('div', { class: 'flex gap-8 justify-end' }, [
      el('button', { class: 'btn', type: 'button', onclick: () => close() }, 'Cancel'),
      saveBtn,
    ]),
  ]);
  close = openModal('group', el('div', { class: 'settings-modal w-460' }, [
    el('div', { class: 'settings-head' }, el('h2', { class: 'modal-title', text: group ? group.label : 'New group' })),
    el('div', { class: 'settings-body mt-14' }, form),
  ]));
}

/** The groups, `users` counted in each, with what the signed-in admin
 *  (`holds(name)`) may do to them; `reload` once one changed. */
export function groupsPanel(groups, users, holds, reload) {
  const said = el('div', { role: 'alert' });
  const remove = async (g) => {
    if (!await confirmDialog(`Remove ${g.label}?`, 'Nobody is in it. Anything open to this group alone is left to admins.')) return;
    const go = () => api.removeGroup(g.id).then(() => { toast(`${g.label}: removed`); reload(); },
      (e) => said.replaceChildren(failed(`${g.label} wasn't removed`, e, go)));
    await go();
  };
  const row = (g) => {
    const n = users.filter((u) => u.group === g.id).length;
    return el('div', { class: 'row static' }, [
      el('span', { class: 'row-title', text: g.label }),
      el('span', { class: 'row-sub pre-wrap', title: `Named ${g.id} in plugins' settings`, text: `${mayDo(g)} · ${people(n)}${g.builtin ? '' : ` · ${g.id}`}` }),
      el('span', { class: 'row-meta' }, g.builtin ? el('span', { class: 'tag' }, 'Built in') : [
        el('button', { class: 'btn btn-xs', type: 'button', 'aria-label': `Edit ${g.label}`, onclick: () => editGroup(g, holds, reload) }, 'Edit'),
        el('button', {
          class: 'btn btn-xs', type: 'button', 'aria-label': `Remove ${g.label}`, disabled: n > 0,
          title: n ? 'Move everyone in it to another group first' : '', onclick: () => remove(g),
        }, 'Remove'),
      ]),
    ]);
  };
  return el('div', { class: 'mt-12' }, [
    el('div', { class: 'group-head' }, el('span', {}, 'Groups')),
    el('p', { class: 'muted' }, 'What each may do. A limit or rule a plugin keeps by group starts empty for a new one.'),
    said,
    el('div', { class: 'rows mb-12' }, groups.map(row)),
    el('button', { class: 'btn', type: 'button', onclick: () => editGroup(null, holds, reload) }, 'New group'),
  ]);
}
