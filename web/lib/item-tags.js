// An item's tags in the inspector: each value of a field of kind `tags` a
// link to the library filtered by it, over every media type; and the
// user's own (`tag`), added and taken off here.

import { api, isDemo } from './api.js';
import { el, failed, suggest, termText } from './dom.js';
import { viewReading } from './reading.js';
import { cache, can } from '../app.js';

/** The field the server fills with the user's own tags, on every media type. */
export const OWN = 'tag';

/** The most of the user's tags offered as they type. */
const OFFERED = 12;

const same = (a, b) => a.toLowerCase() === b.toLowerCase();
const has = (list, t) => list.some((x) => same(x, t));

/** The view browsing the merged library (by media type, reading the
 *  library), if a plugin offers one. */
function libraryView() {
  return viewReading(cache.contributions && cache.contributions.views, 'library');
}

/** `value` of `field` as a chip: a link to the library filtered by it,
 *  over every media type, when a plugin offers the library. */
export function tagLink(field, value) {
  const v = libraryView();
  if (!v) return el('span', { class: 'tag' }, value);
  const q = termText({ field: field.id, value });
  return el('a', {
    class: 'tag tag-link',
    href: `#view?${new URLSearchParams({ plugin: v.plugin, id: v.id, q })}`,
    title: `Everything with ${field.label}: ${value}`,
  }, value);
}

/** Item `i`'s own tags (`tag`: the user's, and any its plugin gave), each a
 *  link; the user's taken off, and new ones added, at once (`i` changed
 *  with them), a failure undone and said with a Retry. Null when there are
 *  none and the user can't add any. */
export function ownTags(i) {
  const field = { id: OWN, label: 'Tags' };
  const values = () => [].concat((i.fields || {})[OWN] ?? []).map(String).filter(Boolean);
  const may = isDemo() || can('own_settings');
  const ids = Object.keys(i.external_ids || {}).length > 0;
  if (!values().length && !may) return null;
  // The user's tags, once read: only theirs can be taken off.
  let mine = null;
  const chips = el('div', { class: 'inspector-tags' });
  const notice = el('div');
  const set = (list) => { i.fields = { ...(i.fields || {}), [OWN]: list }; };
  const draw = () => chips.replaceChildren(...values().map((t) => el('span', { class: 'own-tag' }, [
    tagLink(field, t),
    may && ids && mine && has(mine, t)
      ? el('button', { type: 'button', class: 'term-remove', 'aria-label': `Remove tag ${t}`, text: '×', onclick: () => change(t, false) })
      : null,
  ])));
  const change = async (t, on) => {
    const wasMine = has(mine || [], t);
    const undo = () => {
      set(on ? values().filter((x) => !same(x, t)) : [...values(), t]);
      if (on && !wasMine) mine = mine.filter((x) => !same(x, t));
    };
    set(on ? [...values(), t] : values().filter((x) => !same(x, t)));
    if (on && !wasMine) mine = [...(mine || []), t];
    notice.replaceChildren();
    draw();
    try {
      await api.tagItem(t, i, on);
    } catch (error) {
      undo();
      draw();
      notice.replaceChildren(failed(`Couldn't ${on ? 'add' : 'remove'} the tag "${t}"`, error, () => change(t, on)));
    }
  };
  const load = () => api.userTags().then((answer) => {
    mine = (answer && answer.tags) || [];
    draw();
  }, (error) => notice.replaceChildren(failed("Couldn't load your tags", error, () => { notice.replaceChildren(); load(); })));
  draw();
  if (!may) return chips;
  if (!ids) return el('div', {}, [chips, el('div', { class: 'muted text-xs mt-6' }, 'Its plugin gives it no ids to keep your tags by.')]);
  load();
  const input = el('input', { class: 'field-input field-compact', type: 'text', placeholder: 'Add a tag…', 'aria-label': 'Add a tag', maxlength: '100' });
  const add = (text) => {
    const t = text.trim();
    input.value = '';
    if (t && !has(values(), t)) change(t, true);
  };
  const offered = (_, asked) => {
    const typed = input.value.trim();
    if (!mine || (!typed && !asked)) return [];
    return mine.filter((t) => !has(values(), t) && t.toLowerCase().includes(typed.toLowerCase())).slice(0, OFFERED).map((t) => ({ label: t }));
  };
  const box = suggest(input, offered, (o) => add(o.label));
  // After the suggestions' own: Enter with none chosen adds what's typed.
  input.addEventListener('keydown', (e) => {
    if (e.key !== 'Enter' || e.defaultPrevented) return;
    e.preventDefault();
    add(input.value);
  });
  return el('div', {}, [chips, el('div', { class: 'own-tag-add mt-6' }, box), notice]);
}
