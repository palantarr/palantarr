// A list's row that opens, where it stands, to the whole of what it says and
// what can be done about it.

import { el } from './el.js';

/** A row: a dot of `tone`, `title`, `text` cut to its line until it's
 *  opened, `aside` at its end. Opened (by a click anywhere on it, or its
 *  title, a button), `text` is whole, with what `actions()` gives under it.
 *  `more`: it says in words that it opens. */
export function openingRow({ tone, title, text, aside = [], actions = () => [], more = false }) {
  const says = el('span', { class: 'row-more', 'aria-hidden': 'true' });
  const acts = el('div', { class: 'row-actions', hidden: true });
  const show = (open) => {
    row.classList.toggle('open', open);
    button.setAttribute('aria-expanded', String(open));
    says.textContent = `${more ? (open ? 'Less ' : 'More ') : ''}${open ? '▾' : '▸'}`;
    acts.replaceChildren(...(open ? actions() : []));
    acts.hidden = !acts.childElementCount;
  };
  const button = el('button', { class: 'row-title row-open', type: 'button', onclick: () => show(!row.classList.contains('open')) }, title);
  const row = el('div', { class: 'row static opening' }, [
    el('span', { class: `doctor-dot ${tone}` }), button, el('span', { class: 'row-sub' }, text), ...aside, says, acts,
  ]);
  show(false);
  return row;
}
