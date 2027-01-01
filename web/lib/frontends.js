// Custom frontends, for admins: a profile of the app (its screens, media
// types, who it's for, what a device starts by keeping), the ones plugins
// ready-make, which group is locked to which, and inviting someone to one.

import { api } from './api.js';
import { el, failed, readOr, toast } from './dom.js';
import { groupLabels } from './groups.js';
import { showInvite } from './invite.js';
import { anyRule, limitIn, tagsIn } from './keep-rules.js';
import { cache, typeName } from '../app.js';

/** A button that does `work` (once the user agrees to `ask`, if given),
 *  then toasts what `done` says and reloads the frontends card (`load`); a
 *  failure is toasted. */
function frontendAction(label, work, done, load, { ask, ...attrs } = {}) {
  return el('button', {
    type: 'button',
    class: 'btn btn-xs',
    ...attrs,
    onclick: async () => {
      if (ask && !confirm(ask)) return;
      try {
        toast(done(await work()));
        await load();
      } catch (e) { toast(e.message || String(e), true); }
    },
  }, label);
}

/** Plugins' premade frontends, each to enable or clone. */
function premadeList(premade, load) {
  if (!premade.length) return el('p', { class: 'muted m-0 mb-10' }, 'No live plugins declare premade frontends.');
  return el('div', { class: 'rows mb-12' }, premade.map((p) => el('div', { class: 'row static' }, [
    el('span', { class: 'row-title' }, `${p.name} (${p.plugin_name})`),
    el('span', { class: 'row-sub' }, p.description || `/f/${p.default_slug}`),
    el('span', { class: 'row-meta inline-flex gap-4' }, [
      frontendAction('Enable', () => api.enablePremadeFrontend(p.plugin, p.id, { clone: false }), (fe) => `Enabled frontend /f/${fe.slug}`, load, { class: 'btn btn-xs btn-primary' }),
      frontendAction('Clone', () => api.enablePremadeFrontend(p.plugin, p.id, { clone: true }), (fe) => `Cloned frontend /f/${fe.slug}`, load),
    ]),
  ])));
}

/** The frontends configured, each to open, make public or private, switch
 *  on or off, or delete. */
function configuredList(frontends, groups, load) {
  if (!frontends.length) return el('p', { class: 'muted m-0 mb-10' }, 'No custom frontends configured yet.');
  return el('div', { class: 'rows mb-12' }, frontends.map((fe) => el('div', { class: 'row static two-line' }, [
    el('span', { class: 'tag ' + (fe.enabled ? 'ok' : 'warn') }, fe.enabled ? 'On' : 'Off'),
    fe.public ? el('span', { class: 'tag warn', title: `Unauthenticated read-only access at /p/${fe.slug}` }, 'Public') : null,
    el('span', { class: 'row-title' }, fe.name),
    el('span', { class: 'row-sub' }, [
      `/f/${fe.slug}`,
      fe.public ? `/p/${fe.slug}` : null,
      fe.allowed_groups && fe.allowed_groups.length ? `groups: ${groupLabels(fe.allowed_groups, groups)}` : 'all groups',
      fe.media_types && fe.media_types.length ? `${fe.media_types.map(typeName).join(', ')} only` : null,
      fe.allow_search ? 'search' : null,
      fe.large ? 'large type' : null,
    ].filter(Boolean).join(' · ')),
    el('span', { class: 'row-meta inline-flex gap-4' }, [
      el('a', { class: 'btn btn-xs', href: `#f/${fe.slug}` }, 'Open'),
      fe.public ? el('a', { class: 'btn btn-xs', href: `#p/${fe.slug}`, title: `Open unauthenticated public view /p/${fe.slug}` }, 'Public ↗') : null,
      el('button', { type: 'button', class: 'btn btn-xs', onclick: () => showInvite(fe, load) }, 'Invite…'),
      frontendAction(fe.public ? 'Make private' : 'Make public', () => api.updateFrontend(fe.slug, { public: !fe.public }),
        () => `${fe.name}: ${fe.public ? 'public access disabled' : `public at /p/${fe.slug}`}`, load,
        fe.public ? {} : { ask: `Expose /p/${fe.slug} without sign-in? Anyone who can reach this host will see its views as a read-only anonymous user.` }),
      frontendAction(fe.enabled ? 'Disable' : 'Enable', () => api.updateFrontend(fe.slug, { enabled: !fe.enabled }),
        () => `${fe.name}: ${fe.enabled ? 'disabled' : 'enabled'}`, load),
      frontendAction('Delete', () => api.deleteFrontend(fe.slug), () => `Deleted /f/${fe.slug}`, load, { ask: `Delete frontend /f/${fe.slug}?` }),
    ]),
  ])));
}

/** Which of `groups` a new frontend is open to: `{ node, ids }`. With none
 *  known (who manages plugins may not see them), their ids typed. */
function groupsField(groups) {
  if (!groups.length) {
    const typed = el('input', { type: 'text', class: 'field-input', placeholder: 'Allowed groups by id (blank = all)' });
    return { node: typed, ids: () => typed.value.split(',').map((s) => s.trim()).filter(Boolean) };
  }
  const boxes = groups.map((g) => ({ id: g.id, label: g.label, box: el('input', { type: 'checkbox' }) }));
  const node = el('div', { class: 'flex flex-wrap gap-6 items-center text-sm' }, [
    el('span', { class: 'muted' }, 'Open to (none ticked: every group)'),
    ...boxes.map((b) => el('label', { class: 'inline-flex gap-4 items-center' }, [b.box, b.label])),
  ]);
  return { node, ids: () => boxes.filter((b) => b.box.checked).map((b) => b.id) };
}

/** Which media types a new frontend shows: `{ node, ids }`. */
function typesField() {
  const boxes = cache.mediaTypes.map((t) => ({ id: t.id, name: t.name, box: el('input', { type: 'checkbox' }) }));
  const node = boxes.length ? el('div', { class: 'flex flex-wrap gap-6 items-center text-sm' }, [
    el('span', { class: 'muted' }, 'Shows only (none ticked: every media type)'),
    ...boxes.map((b) => el('label', { class: 'inline-flex gap-4 items-center' }, [b.box, b.name])),
  ]) : null;
  return { node, ids: () => boxes.filter((b) => b.box.checked).map((b) => b.id) };
}

/** What a device keeping a copy starts by keeping offline, for a frontend:
 *  `{ node, rules }`, null rules with none asked for. */
function keepField() {
  const requested = el('input', { type: 'checkbox' });
  const tags = el('input', { type: 'text', class: 'field-input', placeholder: "Tags whose titles are kept offline (e.g. holiday)", 'aria-label': 'Tags whose titles are kept offline' });
  const limit = el('input', { type: 'number', min: '1', step: 'any', class: 'field-input field-compact limit-input', value: '20', 'aria-label': 'The most kept offline, in GiB' });
  const node = el('div', { class: 'd-grid gap-6' }, [
    el('div', { class: 'muted text-sm' }, 'On a device that keeps a copy, to begin with (its user can change it):'),
    el('label', { class: 'flex gap-6 items-center text-sm' }, [requested, el('span', { class: 'muted' }, 'Keep what they asked for, as it arrives')]),
    tags,
    el('label', { class: 'flex gap-6 items-center text-sm' }, [el('span', { class: 'muted' }, 'At most'), limit, el('span', { class: 'muted' }, 'GiB')]),
  ]);
  const rules = () => {
    const now = { requested: requested.checked, tags: tagsIn(tags.value), limit_bytes: limitIn(limit.value) };
    if (!anyRule(now)) return null;
    if (!now.limit_bytes) throw new Error('The limit is a number of GiB, more than 0');
    return now;
  };
  return { node, rules };
}

/** The form for a new frontend, open to some of `groups` or all. */
function newFrontendForm(groups, load) {
  const slugIn = el('input', { type: 'text', class: 'field-input', placeholder: 'slug (e.g. kids-portal)' });
  const nameIn = el('input', { type: 'text', class: 'field-input', placeholder: 'Display name' });
  const viewsIn = el('input', { type: 'text', class: 'field-input', placeholder: 'Views: plugin:view, ... (e.g. palantarr-requests:requests)' });
  const allowed = groupsField(groups);
  const types = typesField();
  const keep = keepField();
  const brandNameIn = el('input', { type: 'text', class: 'field-input', placeholder: 'Branding name override (optional)' });
  const searchChk = el('input', { type: 'checkbox' });
  const largeChk = el('input', { type: 'checkbox' });
  const publicChk = el('input', { type: 'checkbox' });
  const create = async () => {
    const views = viewsIn.value.split(',').map((s) => s.trim()).filter(Boolean).map((pair) => {
      const [plugin, view] = pair.split(':', 2);
      return { plugin: (plugin || '').trim(), view: (view || '').trim() };
    }).filter((v) => v.plugin && v.view);
    return api.createFrontend({
      slug: slugIn.value.trim(),
      name: nameIn.value.trim(),
      enabled: true,
      public: publicChk.checked,
      allowed_groups: allowed.ids(),
      media_types: types.ids(),
      keep: keep.rules(),
      views,
      widgets: [],
      allow_search: searchChk.checked,
      hide_sidebar: true,
      large: largeChk.checked,
      branding: brandNameIn.value.trim() ? { app_name: brandNameIn.value.trim() } : null,
    });
  };
  return el('div', { class: 'd-grid gap-6 mb-10' }, [
    el('div', { class: 'flex gap-6' }, [slugIn, nameIn]),
    viewsIn,
    brandNameIn,
    allowed.node,
    types.node,
    el('label', { class: 'flex gap-6 items-center text-sm' }, [searchChk, el('span', { class: 'muted' }, 'Allow search in this frontend')]),
    el('label', { class: 'flex gap-6 items-center text-sm' }, [largeChk, el('span', { class: 'muted' }, 'Large type, for a TV across the room and a remote or a pad')]),
    el('label', { class: 'flex gap-6 items-center text-sm' }, [publicChk, el('span', { class: 'muted' }, 'Allow public (unauthenticated) access at /p/<slug> — read-only anonymous user; off by default')]),
    keep.node,
    el('div', {}, frontendAction('Create frontend', create, (fe) => `Created /f/${fe.slug}`, load, { class: 'btn btn-xs btn-primary' })),
  ]);
}

/** Each group but admin's lock-in to one frontend, or none; null with no
 *  group or frontend to choose. */
function groupLocks(groups, frontends, locks, load) {
  const lockableGroups = groups.filter((g) => g.id !== 'admin');
  if (!lockableGroups.length || !frontends.length) return null;
  const lockSelects = new Map();
  return el('div', { class: 'rows mt-8' }, lockableGroups.map((g) => {
    const cur = (locks.find((l) => l.group === g.id) || {}).frontend_slug || '';
    const sel = el('select', { class: 'view-select' }, [
      el('option', { value: '', selected: !cur }, 'None (full app)'),
      ...frontends.map((fe) => el('option', { value: fe.slug, selected: cur === fe.slug }, `/f/${fe.slug} (${fe.name})`)),
    ]);
    lockSelects.set(g.id, sel);
    sel.addEventListener('change', async () => {
      const next = [];
      for (const [grp, s] of lockSelects.entries()) if (s.value) next.push({ group: grp, frontend_slug: s.value });
      try {
        await api.saveFrontendLocks(next);
        toast('Group locks saved');
      } catch (e) { toast(e.message || String(e), true); await load(); }
    });
    return el('div', { class: 'row static' }, [
      el('span', { class: 'row-title' }, g.label || g.id),
      el('span', { class: 'row-meta' }, sel),
    ]);
  }));
}

/** Admin card for Custom Frontends (portals), plugin premade defaults, and per-group lock-in. */
export function frontendsCard(card) {
  const box = el('div', {}, el('div', { class: 'muted text-sm' }, 'Loading custom frontends…'));
  const load = async () => {
    try {
      const [data, userList] = await Promise.all([api.frontends(), readOr('the users and groups', api.users(), { groups: [] })]);
      const frontends = data.frontends || [];
      const groups = (userList && userList.groups) || [];
      const lockRows = groupLocks(groups, frontends, data.locks || [], load);
      box.replaceChildren(...[
        el('p', { class: 'muted mt-0' }, 'A profile of the app for some people: its screens, the media types it shows, and what their devices start by keeping. Each is at #f/<slug> (or /f/<slug>); the server holds a group locked to one to it.'),
        el('div', { class: 'group-head mt-0' }, el('span', {}, 'Premade templates from plugins')),
        premadeList(data.premade || [], load),
        el('div', { class: 'group-head' }, el('span', {}, 'Configured frontends')),
        configuredList(frontends, groups, load),
        newFrontendForm(groups, load),
        lockRows ? el('div', { class: 'group-head' }, el('span', {}, 'Per-group lock-in')) : null,
        lockRows,
      ].filter(Boolean));
    } catch (e) {
      box.replaceChildren(failed("Couldn't load the custom frontends", e, load));
    }
  };
  load();
  return card('Custom frontends', box);
}
