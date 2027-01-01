// Inviting someone to a frontend: a link (and its code to scan) that names
// this server and the frontend, and nothing else. It lets nobody in: they
// sign in with their own account. Who should start in a group is said here
// beforehand, by the email they sign in with.

import { api, apiOrigin } from './api.js';
import { copyText, el, failed, readOr, toast } from './dom.js';
import { openModal } from './modal.js';
import { inviteLink, onlyHere } from './setup-find.js';
import { can } from '../app.js';
import { qrSvg } from '../invite/qr.js';

function copyButton(link) {
  return el('button', {
    type: 'button',
    class: 'btn btn-primary',
    onclick: () => copyText(link).then(() => toast('Link copied'), (err) => {
      console.warn('The invite link wasn\'t copied', err);
      toast('This browser didn\'t allow copying: select the link instead', true);
    }),
  }, 'Copy the link');
}

/** Who will start in a group when they first sign in, and adding one, who
 *  starts in `suggested`. */
export function expectedPeople(suggested) {
  const box = el('div', {}, el('p', { class: 'muted text-sm' }, 'Loading who is expected…'));
  const load = () => api.users().then(draw, (err) => {
    box.replaceChildren(failed("Couldn't load the users", err, load));
  });
  const draw = ({ groups, expected }) => {
    const email = el('input', { type: 'email', class: 'field-input', placeholder: 'someone@example.com', 'aria-label': 'The email they sign in with' });
    const group = el('select', { class: 'view-select', 'aria-label': 'Their group' }, groups.map((g) => el('option', { value: g.id }, g.label)));
    group.value = groups.some((g) => g.id === suggested) ? suggested : 'user';
    const said = el('div', { role: 'alert' });
    const change = (work, done) => work.then(() => { toast(done); return load(); }, (err) => { said.replaceChildren(failed('Not saved', err)); });
    const add = (e) => {
      e.preventDefault();
      if (email.value.trim()) change(api.expectUser(email.value.trim(), group.value), `${email.value.trim()} starts in ${group.selectedOptions[0].textContent}`);
    };
    const label = (id) => (groups.find((g) => g.id === id) || { label: id }).label;
    box.replaceChildren(
      el('form', { class: 'flex flex-wrap gap-6', onsubmit: add }, [email, group, el('button', { class: 'btn', type: 'submit' }, 'Add')]),
      said,
      el('div', { class: 'rows mt-8' }, (expected || []).map((p) => el('div', { class: 'row static' }, [
        el('span', { class: 'row-title' }, p.id),
        el('span', { class: 'row-sub' }, `starts in ${label(p.group)}`),
        el('span', { class: 'row-meta' }, el('button', {
          type: 'button', class: 'btn btn-xs', 'aria-label': `Forget ${p.id}`, onclick: () => change(api.unexpectUser(p.id), `${p.id}: forgotten`),
        }, 'Forget')),
      ]))),
    );
  };
  load();
  return box;
}

/** The invite to `fe`, a frontend configured: `locks` says which groups see
 *  only it. */
export async function showInvite(fe) {
  const link = inviteLink(apiOrigin(), fe.slug);
  const warning = onlyHere(apiOrigin());
  const { locks = [] } = await readOr('the frontends', api.frontends(), {});
  const locked = locks.filter((l) => l.frontend_slug === fe.slug).map((l) => l.group);
  const suggested = locked[0] || (fe.allowed_groups || [])[0] || 'user';
  let close = () => {};
  close = openModal('invite', el('div', { class: 'settings-modal w-460' }, [
    el('div', { class: 'settings-head' }, [
      el('h2', { class: 'modal-title' }, `Invite to ${fe.name}`),
      el('button', { class: 'icon-btn', title: 'Close', 'aria-label': 'Close', onclick: () => close() }, '✕'),
    ]),
    el('div', { class: 'settings-body mt-14' }, [
      el('p', {}, 'Send this link, or have them scan the code in the app. It says where to go and lets nobody in: they sign in with their own account.'),
      warning ? el('p', { class: 'notice' }, warning) : null,
      el('p', { class: 'invite-link' }, link),
      el('div', { class: 'my-12' }, copyButton(link)),
      qrSvg(link, `The invite to ${fe.name}, to scan with the app`) || el('p', { class: 'muted' }, 'The link is too long for a code.'),
      ...(can('manage_users') ? [
        el('h3', { class: 'mt-14' }, 'Someone who has never signed in'),
        el('p', { class: 'muted text-sm' }, 'Say which group they start in, by the email they sign in with. Without this they start in User.'),
        locked.length ? null : el('p', { class: 'muted text-sm' }, 'No group is locked to this frontend, so they can open the whole app too. Lock one under Per-group lock-in.'),
        expectedPeople(suggested),
      ] : []),
    ].filter(Boolean)),
  ]));
}
