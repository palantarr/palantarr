// What the app's setup draws its steps of (setup.js, setup-certificate.js).

import { el } from './el.js';

export const say = (...text) => el('p', {}, text);
export const aside = (...text) => el('p', { class: 'muted' }, text);

/** An answer: what it does, and under it a line of what that means. The
 *  likely one is focused; one that's `main` looks it, the focus elsewhere. */
export function answer(label, onclick, { likely = false, main = likely, means = null } = {}) {
  return el('button', { class: 'btn setup-answer' + (main ? ' btn-primary' : ''), type: 'button', onclick, ...(likely ? { autofocus: '' } : {}) }, [
    el('span', {}, label),
    means ? el('span', { class: 'setup-means' }, means) : null,
  ]);
}

export const working = (text) => el('p', { class: 'setup-working', role: 'status' }, [el('span', { class: 'doctor-dot unknown' }), el('span', {}, text)]);

/** What went wrong, or is to be thought about first. */
export const warn = (...text) => el('p', { class: 'setup-problem', role: 'alert' }, text);
