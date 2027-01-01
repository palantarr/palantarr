// Keeping items offline: a device keeping a copy of its server (the desktop
// app's own server, following it) keeps an item's files and its art in its
// data folder, to play with the server out of reach. The device's server
// does the work (`PUT /api/v1/kept/...`); the page starts it, says how it
// goes and what it takes, and removes it.

import { api } from './api.js';
import { bytes, el } from './dom.js';
import { sameTitle } from './el.js';
import { anyRule, rulesForm, rulesSaid } from './keep-rules.js';

/** How often a keeping under way is asked about. */
const POLL_MS = 1000;
/** How often Settings asks while the user's rules may start one. */
const RULES_POLL_MS = 5000;

/** The line in `list` of item `i` (a library row), whichever copy of it was
 *  kept: the one shown first. */
function lineOf(list, i) {
  const its = ((list && list.items) || []).filter((k) => sameTitle(i, k));
  return its.find((k) => k.plugin === i.plugin && k.item_id === i.id) || its[0] || null;
}

/** The copy of item `i` that `list` has kept whole here (its line), or null. */
export function keptCopy(list, i) {
  const whole = ((list && list.items) || []).filter((k) => !!k.kept_at && !(k.missing || []).length);
  return lineOf({ items: whole }, i);
}

/** Whether `list` has item `i` kept whole here. */
export const isKept = (list, i) => !!keptCopy(list, i);

/** A kept line in words, and its tone (a doctor dot's). */
export function keptLine(k) {
  const p = k.progress;
  if (p && p.error) return { tone: 'red', text: `Couldn't keep ${k.kept_at ? 'the new copy (the one here still plays)' : 'it offline'}: ${p.error}` };
  if (p) {
    const of = p.total_bytes ? ` of ${bytes(p.total_bytes)} (${Math.floor((100 * p.done_bytes) / p.total_bytes)}%)` : '';
    return { tone: 'unknown', text: `${k.kept_at ? 'The copy here plays while a new one is kept: ' : ''}${p.step}… ${bytes(p.done_bytes)}${of}` };
  }
  if (k.missing && k.missing.length) {
    const gone = k.missing.join(', ');
    return { tone: 'red', text: `Kept, but ${gone} ${k.missing.length === 1 ? 'is' : 'are'} gone: not available offline` };
  }
  const why = k.rule ? `, by your rules: ${k.rule}` : '';
  if (k.server_copy === 'changed') {
    return { tone: 'amber', text: `Out of date: the server's copy changed. This one plays until the new one is kept.${k.rule ? ` Your rules keep it: ${k.rule}.` : ''}` };
  }
  if (k.needs_server) {
    return { tone: 'amber', text: `Kept, ${bytes(k.size_bytes)}${why}, but not all that opens it: it may open only with the server in reach. ${k.needs_server}` };
  }
  return { tone: 'green', text: `Kept offline, ${bytes(k.size_bytes)}${why}` };
}

/** What `list` takes in all, in words: with what opens it, where that's
 *  kept too. */
export function keptTotal(list) {
  const openers = list.openers_bytes ? `, ${bytes(list.openers_bytes)} of it to open them` : '';
  return `Kept offline: ${bytes(list.total_bytes)}${openers}`;
}

/** What can be done about kept line `k`, each `[label, 'keep' | 'remove']`:
 *  under way the first time, stopping it. */
export function keptActions(k) {
  const p = k.progress;
  // Removing one kept while it's kept again would take the copy here too.
  if (p && !p.error) return k.kept_at ? [] : [['Cancel', 'remove']];
  const remove = [k.kept_at ? 'Remove' : 'Dismiss', 'remove'];
  if (p) return [['Retry', 'keep'], remove];
  if ((k.missing || []).length || k.server_copy === 'changed' || k.needs_server) return [['Keep again', 'keep'], remove];
  return k.rule ? [['Always keep', 'keep'], remove] : [remove];
}

/** Whether `list` has a keeping still under way. */
export const underWay = (list) => (list.items || []).some((k) => k.progress && !k.progress.error);

/** Whether the server followed lets its user keep items offline, by its
 *  answer in `list`; not said yet, no. */
export const mayKeep = (list) => ((list && list.permissions) || []).includes('keep_offline');

/** Asks `read` for the list, `show`ing each answer, again every `ms` while
 *  a keeping is under way and `shown()` says it's still on screen; every
 *  `rulesMs`, if given, while the user's rules may start one. */
export function follow(read, show, shown, ms = POLL_MS, rulesMs = 0) {
  const once = () => read().then((list) => {
    show(list);
    const next = underWay(list) ? ms : (anyRule(list.rules) && rulesMs);
    if (next && shown()) setTimeout(once, next);
  }, (err) => {
    console.error('What\'s kept offline couldn\'t be read', err);
    show(null, err);
  });
  once();
}

const dot = (tone) => el('span', { class: 'doctor-dot ' + tone });

/** Why the user's rules passed item `i` over, if they did. */
function passedOver(list, i) {
  const p = (list.passed_over || []).find((x) => sameTitle(i, x));
  return p ? [el('span', { class: 'muted text-xs' }, `Not kept by your rules: ${p.why}`)] : [];
}

/** The inspector's Keep offline control for item `i`: the button (for who
 *  may keep it), or how keeping it goes, or that it's kept, with Remove. */
export function keepControl(i) {
  const box = el('span', { class: 'inline-flex gap-6 items-center' });
  const button = (label, onclick) => el('button', { class: 'btn', type: 'button', onclick }, label);
  const act = (call, what) => () => {
    box.replaceChildren(dot('unknown'), el('span', { class: 'text-sm' }, what));
    call().then(watch, (err) => {
      console.error(`Couldn't ${what.toLowerCase()}`, err);
      box.replaceChildren(dot('red'), el('span', { class: 'text-sm' }, `${err.message} `), button('Retry', act(call, what)));
    });
  };
  // What's done is done to the copy that's kept; none is, the one shown.
  let copy = { plugin: i.plugin, item_id: i.id };
  const keep = act(() => api.keep(copy.plugin, i.media_type, copy.item_id), 'Keeping it offline…');
  const remove = act(() => api.unkeep(copy.plugin, i.media_type, copy.item_id), 'Removing…');
  const show = (list, err) => {
    if (err) return box.replaceChildren(dot('red'), el('span', { class: 'text-sm' }, `What's kept couldn't be read: ${err.message} `), button('Retry', watch));
    const k = lineOf(list, i);
    copy = k || { plugin: i.plugin, item_id: i.id };
    if (!k) return box.replaceChildren(...(mayKeep(list) ? [button('⤓ Keep offline', keep), ...passedOver(list, i)] : []));
    const { tone, text } = keptLine(k);
    const does = { keep, remove };
    return box.replaceChildren(dot(tone), el('span', { class: 'text-sm' }, text + ' '), ...keptActions(k).map(([label, what]) => button(label, does[what])));
  };
  function watch() { follow(api.kept, show, () => box.isConnected); }
  watch();
  return box;
}

/** One kept line in Settings, with what can be done about it (`act(call)`). */
function keptRow(k, act) {
  const { tone, text } = keptLine(k);
  const calls = { keep: api.keep, remove: api.unkeep };
  return el('div', { class: 'row static tight kept-row' }, [
    el('span', { class: 'row-title text-sm' }, k.title || k.item_id),
    el('span', { class: 'row-meta' }, [
      dot(tone), el('span', { class: 'muted text-xs' }, text),
      ...keptActions(k).map(([label, what]) => el('button', {
        class: 'btn btn-xs',
        type: 'button',
        onclick: () => act(() => calls[what](k.plugin, k.media_type, k.item_id)),
      }, label)),
    ]),
  ]);
}

/** Settings' list of what this device keeps offline: each with its size
 *  and Remove, and the total; the user's rules, for who may keep items; and
 *  what the rules did. The rules' form is drawn once: it's being typed in. */
export function keptPanel() {
  const kept = el('div', {});
  const rules = el('div', { class: 'mt-6' });
  const said = el('div', {});
  const panel = el('div', { class: 'mb-12' }, [kept, rules, said]);
  const act = (call) => call().then(watch, (err) => {
    console.error('What\'s kept offline couldn\'t be changed', err);
    show(null, err);
  });
  let drawn = null;
  const show = (list, err) => {
    // As it was: left alone, with the focus and what's open in it.
    const now = err ? null : JSON.stringify(list);
    if (now && now === drawn) return undefined;
    drawn = now;
    if (err) {
      return kept.replaceChildren(el('div', { class: 'server-status' }, [
        dot('red'), el('span', {}, `What's kept offline couldn't be read or changed: ${err.message} `),
        el('button', { class: 'btn btn-xs', type: 'button', onclick: watch }, 'Retry'),
      ]));
    }
    const items = list.items || [];
    const head = el('h3', {}, items.length ? keptTotal(list) : 'Kept offline');
    kept.replaceChildren(head, items.length
      ? el('div', { class: 'rows' }, items.map((k) => keptRow(k, act)))
      : el('p', { class: 'muted' }, 'Nothing yet: Keep offline on an item keeps its files and art on this device.'));
    said.replaceChildren(...rulesSaid(list));
    if (list.rules && mayKeep(list) && !rules.childElementCount) rules.append(rulesForm(list.rules, list.metered, watch));
    return undefined;
  };
  // One round of asking at a time: a newer one ends the one before.
  let round = 0;
  function watch() {
    round += 1;
    const mine = round;
    follow(api.kept, (list, err) => { if (mine === round) show(list, err); }, () => mine === round && panel.isConnected, POLL_MS, RULES_POLL_MS);
  }
  watch();
  return panel;
}
