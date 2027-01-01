// Whose a plugin's upstream account is, in its details: what it draws from
// that account is shown to that one user, and only their places go to it.

import { el } from './el.js';
import { notSaved } from './failures.js';

/** What's said of `name`'s account, being `account` (`{ user, everyones }`). */
export function accountSays(name, { user, everyones }) {
  if (everyones) return `There's no login here, so what this account did in ${name} is yours.`;
  if (!user) return `Nobody's: no one sees what this account did in ${name}, or saves places to it, until you say whose it is.`;
  return `Only ${user} sees what this account did in ${name}, or saves places to it.`;
}

/** Whose `name`'s account is, and changing it: `save(user or null)` answers
 *  its settings as they're then; `me` is the admin's own id, `suggested`
 *  those of the users they may see (a promise). */
export function accountPanel(name, account, { save, me, suggested, toast }) {
  const box = el('div', { class: 'plugin-setting' });
  const draw = (now) => {
    const said = el('div', { class: `plugin-setting-help ${now.user || now.everyones ? 'muted text-xs' : 'notice'}`, role: 'status', id: 'plugin-account-said' }, accountSays(name, now));
    const head = el('div', { class: 'plugin-setting-head' }, el('span', {}, 'Whose account it is'));
    if (now.everyones) { box.replaceChildren(head, said); return; }
    const list = el('datalist', { id: 'plugin-account-users' });
    const input = el('input', {
      type: 'email', class: 'field-input', value: now.user || '', placeholder: 'The email they sign in with',
      'aria-label': 'Whose account it is', 'aria-describedby': 'plugin-account-said', list: 'plugin-account-users',
    });
    suggested.then((ids) => list.replaceChildren(...ids.map((value) => el('option', { value }))));
    const change = async (user) => {
      try {
        const { account: then } = await save(user || null);
        draw(then);
        toast(then.user ? `${name}: its account is ${then.user}'s` : `${name}: its account is nobody's`);
      } catch (e) {
        console.error(`${name}: whose account it is wasn't saved`, e);
        toast(notSaved(e), true);
      }
    };
    const button = (text, onclick) => el('button', { type: 'button', class: 'btn btn-xs', onclick }, text);
    box.replaceChildren(head, input, list, said, el('div', { class: 'flex flex-wrap gap-6 mt-8' }, [
      button('Save whose it is', () => change(input.value.trim())),
      now.user === me ? null : button("It's mine", () => change(me)),
      now.user ? button("It's nobody's", () => change(null)) : null,
    ]));
  };
  draw(account);
  return box;
}
