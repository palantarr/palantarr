// A plugin's settings as the admin's form reads them (the server's settings
// view: each setting's declaration, its `source` as the plugin last reported,
// whether something is `stored`, and the stored `value`).

import { el } from './el.js';
import { grouped } from './widget-params.js';

/** A setting with nothing to go on: as the plugin reports it, missing or
 *  invalid; before it reports, nothing stored and no default. */
function unset(x) {
  if (x.source) return x.source === 'missing' || x.source === 'invalid';
  return !x.stored && x.default == null;
}

/** What a plugin needs set, as the SDK's `needs`: each required setting
 *  alone, each `required_group`'s settings together, in order. */
function needs(settings) {
  const out = [];
  const groups = new Map();
  for (const x of settings) {
    if (x.required) out.push([x]);
    if (!x.required_group) continue;
    if (groups.has(x.required_group)) groups.get(x.required_group).push(x);
    else { const need = [x]; groups.set(x.required_group, need); out.push(need); }
  }
  return out;
}

/** The needs none of whose settings has anything to go on. */
export function unmetNeeds(settings) {
  return needs(settings).filter((need) => need.every(unset));
}

/** A setting in an unmet need (`all`: its plugin's settings, for its group). */
export function settingMissing(x, all = [x]) {
  return unmetNeeds(all).some((need) => need.includes(x));
}

/** What a setting's field starts with: what's stored, else its declared
 *  default. One its environment sets starts empty (the value is the
 *  plugin's, not palantarr's). */
export function startingValue(x) {
  if (x.value != null) return x.value;
  if (x.source === 'env') return null;
  return x.default != null ? x.default : null;
}

/** The options of a field that picks a media type, each `[id, name]`, from
 *  the `types` there are, by name (with the id where two share one); first
 *  none, and last the `value` it has if it isn't one of them. */
export function typeChoices(types, value) {
  const each = new Map((types || []).map((t) => [t.id, t]));
  const sorted = [...each.values()].sort((a, b) => a.name.localeCompare(b.name));
  const shared = (t) => sorted.some((o) => o !== t && o.name === t.name);
  const options = [['', sorted.length ? 'Choose a media type' : 'No media types here yet'], ...sorted.map((t) => [t.id, shared(t) ? `${t.name} (${t.id})` : t.name])];
  if (value && !sorted.some((t) => t.id === value)) options.push([value, `${value} (not here now)`]);
  return options;
}

/** The `options` of setting or list field `x` as its form offers them, with
 *  each of `values` (what it has) that isn't one of them last, as it was. */
function offered(x, values) {
  const known = new Set(x.options.map((o) => o.value));
  return [...x.options, ...values.filter((v) => !known.has(v)).map((v) => ({ value: v, label: `${v} (not one of the choices)` }))];
}

/** The labels of the options `text` (one value, or `several` with commas
 *  between) names. */
function labelled(x, text) {
  const label = new Map(x.options.map((o) => [o.value, o.label]));
  return picked(text).map((v) => label.get(v) || v).join(', ');
}

/** The values in `text`, which has commas between them. */
const picked = (text) => String(text ?? '').split(',').map((v) => v.trim()).filter(Boolean);

/** The choices of `x`, of which it has one: first none (its default, if it
 *  has one), and last the `value` it has if it isn't one of them. */
export function optionChoices(x, value) {
  const none = x.source === 'env' ? 'Set by its environment' : x.default != null ? `Default (${labelled(x, x.default)})` : x.required ? 'Choose one' : 'Not set';
  return [{ value: '', label: none }, ...offered(x, value ? [String(value)] : [])];
}

/** `options` as a select's, under their groups' headings. */
export function optionNodes(options) {
  const node = (o) => el('option', { value: o.value }, o.label);
  return grouped(options).flatMap(([group, own]) => (group == null ? own.map(node) : [el('optgroup', { label: group }, own.map(node))]));
}

/** The input of `x`, which has any number of its options: a box for each.
 *  Its `value` is theirs with commas between, as they were until one is
 *  ticked or not. */
function severalInput(x, value, disabled) {
  let text = String(value ?? '');
  const toggle = (option, on) => {
    const others = picked(text).filter((v) => v !== option);
    text = (on ? [...others, option] : others).join(',');
  };
  const has = picked(text);
  const boxes = offered(x, has).map((o) => {
    const box = el('input', { type: 'checkbox', disabled, checked: has.includes(o.value), oninput: () => toggle(o.value, box.checked) });
    return [box, el('label', { class: 'setting-choice' }, [box, el('span', {}, o.label)])];
  });
  const none = x.default != null && x.source !== 'env' ? el('span', { class: 'muted text-xs' }, `None ticked: its default (${labelled(x, x.default)})`) : null;
  const group = el('div', { class: 'setting-choices', role: 'group' }, [...boxes.map(([, label]) => label), none]);
  Object.defineProperties(group, { value: { get: () => text }, disabled: { value: disabled } });
  group.focus = () => boxes[0][0].focus();
  return group;
}

/** `settings` as they are once `values` are saved: a plugin says where each
 *  comes from when it's next heard from, so until then one just saved is
 *  `saved`, and one cleared is its default or missing. */
export function afterSave(settings, values) {
  return settings.map((x) => {
    if (x.source === 'stored' && !x.stored) return { ...x, source: x.default != null ? 'default' : 'missing' };
    const taken = !x.source || x.source === 'stored' || x.source === 'env';
    return x.stored && values[x.id] != null && !taken ? { ...x, source: 'saved' } : x;
  });
}

/** The keys that saving `values` (as the form sends them) clears, each by
 *  its label. The server never sends a key anywhere it wasn't given for: a
 *  change to another setting, or to another field of its list entry, clears
 *  each one not typed again. */
export function forgotten(settings, values) {
  const was = (x) => (Array.isArray(x.value) ? x.value : []);
  const moved = (x, entry, before = {}) => (x.fields || []).some((f) => f.kind !== 'secret' && !samePlace(entry[f.id], before[f.id]));
  const elsewhere = settings.some((x) => {
    const sent = values[x.id];
    if (sent == null || x.kind === 'secret') return false;
    if (x.kind !== 'list') return !samePlace(sent, startingValue(x));
    return sent.length !== was(x).length || sent.some((entry, n) => moved(x, entry, was(x)[n]));
  });
  const named = (x, n, ids) => ids.map((id) => `${x.label}, entry ${n + 1}: ${(x.fields.find((f) => f.id === id) || { label: id }).label}`);
  return settings.flatMap((x) => {
    if (x.source === 'env') return [];
    if (x.kind === 'secret') return elsewhere && x.stored && !(x.id in values) ? [x.label] : [];
    if (x.kind !== 'list') return [];
    if (!(x.id in values)) return elsewhere ? was(x).flatMap((entry, n) => named(x, n, entry.__secrets || [])) : [];
    return (values[x.id] || []).flatMap((entry, n) => {
      const before = was(x)[entry.__keep_index];
      return before && moved(x, entry, before) ? named(x, n, (before.__secrets || []).filter((id) => !entry[id])) : [];
    });
  });
}

/** Whether two values lead to the same place: an address's last slash aside. */
function samePlace(a, b) {
  const plain = (v) => (typeof v === 'string' ? v.trim().replace(/\/+$/, '') : v ?? '');
  return plain(a) === plain(b);
}

/** What a setting's field (of setting or list field `x`) sends for its
 *  `text`: `{ value }` (null when emptied), or `{ error }` for a number the
 *  browser couldn't read (`unreadable`, its input's `validity.badInput`,
 *  when it reads as empty) or JSON can't carry, so it isn't sent as empty. */
export function fieldValue(x, text, unreadable = false) {
  const v = String(text ?? '').trim();
  if (x.kind === 'number') {
    const n = Number(v);
    if (unreadable || (v !== '' && !Number.isFinite(n))) return { error: `${x.label} must be a number` };
    return { value: v === '' ? null : n };
  }
  if (v === '') return { value: null };
  return { value: x.kind === 'bool' ? v === 'true' : v };
}

/** What setting or list field `x`'s empty input shows: its example, else
 *  its default; for a secret, whether one is `set` (`whenSet`, if so). */
export function placeholder(x, set = false, whenSet = '') {
  if (x.kind === 'secret') return set ? whenSet : 'Not set';
  return String(x.example ?? x.default ?? '');
}

/** Setting or list field `x`'s input: a select of its options (a box each,
 *  where it may have several), a Yes/No select for a bool, one of the media
 *  `types` by name for a media type, a box for text of several lines, else
 *  an input of its kind. A secret starts empty. */
export function settingInput(x, { value, disabled = false, placeholder = '', types = [] }) {
  const shown = x.kind === 'secret' || value == null ? '' : String(value);
  if (x.options && x.options.length) {
    if (x.several) return severalInput(x, value, disabled);
    return el('select', { class: 'field-input', disabled, value: shown }, optionNodes(optionChoices(x, value)));
  }
  if (x.kind === 'bool') {
    return el('select', { class: 'field-input', disabled }, [
      el('option', { value: '' }, '–'),
      el('option', { value: 'true', selected: value === true }, 'Yes'),
      el('option', { value: 'false', selected: value === false }, 'No'),
    ]);
  }
  if (x.kind === 'media_type') {
    return el('select', { class: 'field-input', disabled, value: shown }, typeChoices(types, value).map(([id, name]) => el('option', { value: id }, name)));
  }
  if (x.multiline) {
    return el('textarea', { class: 'field-input', rows: 4, disabled, autocomplete: 'off', spellcheck: 'false', value: shown, placeholder });
  }
  const type = { secret: 'password', number: 'number', url: 'url' }[x.kind] || 'text';
  return el('input', { class: 'field-input', type, disabled, autocomplete: 'off', value: shown, placeholder });
}
