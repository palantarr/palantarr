// Copies of all that's the user's, kept in storage of their own (Your
// settings): linked, when and how many, how they went, and brought back.

import { api, isDemo } from './api.js';
import { partsList } from './data-parts.js';
import { confirmDialog } from './dialogs.js';
import { ago, bytes, el, failed, toast } from './dom.js';
import { broughtBack, steps } from './my-data.js';
import { fieldValue, placeholder, settingInput } from './plugin-settings.js';

const WHEN = [['soon', 'Soon after something changes'], ['daily', 'Once a day'], ['weekly', 'Once a week'], ['asked', 'Only when I ask']];
const FORM = [['files', 'Ordinary files in a folder'], ['zip', 'One zip file']];
const KEEP_MAX = 365;
/** How often a copy being made is looked at. */
const LOOK_MS = 1000;
/** How often a plugin that isn't ready is asked again. */
const READY_MS = 5000;

const at = (iso) => new Date(iso).toLocaleString();

/** How the copies to `one` went, in words. */
export function wentWell(one) {
  if (!one.copied_at) return one.options.when === 'asked' ? 'No copy yet: make one with Copy now.' : 'No copy yet.';
  const looked = one.checked_at && Date.parse(one.checked_at) - Date.parse(one.copied_at) > 60000
    ? ` Nothing had changed ${ago(one.checked_at)}.` : '';
  return `Last copy ${ago(one.copied_at)}: ${one.files} files, ${bytes(one.bytes)}.${looked}`;
}

/** What failed, and what to do of it, in words. */
export function wentWrong({ failure }) {
  if (!failure) return null;
  const next = failure.next ? `Tried again by itself ${at(failure.next)}, or press Copy now.` : 'Press Copy now to try again.';
  const todo = failure.refused ? 'Give it another sign-in with Change….' : next;
  return `No copy could be made since ${at(failure.since)}: ${failure.error}. ${todo}`;
}

/** What a user is told wherever they are in the app (`trouble`, as the
 *  server says it), if anything: `{ kind, text }`. */
export function toldOf(trouble) {
  const [first, ...rest] = trouble.failing || [];
  if (first) {
    const more = rest.length ? ` and ${rest.length} more` : '';
    return { kind: 'failing', text: `Copies of your data aren't reaching your storage (${first.label}${more}) since ${at(first.since)}.` };
  }
  return trouble.uncopied
    ? { kind: 'uncopied', text: 'What\'s kept for you here has no copy anywhere else. You can have one kept in storage of your own.' }
    : null;
}

/** What the fields say, for the server: `{ values }`, or `{ error }`. A
 *  secret left empty that's `set` already isn't sent. */
export function filledIn(fields, read, set = []) {
  const values = {};
  for (const f of fields) {
    const { value, error } = fieldValue(f, ...read(f));
    if (error) return { error };
    if (value != null) values[f.id] = value;
    else if (f.required && !set.includes(f.id)) return { error: `${f.label} is needed` };
  }
  return { values };
}

const row = (label, input, about) => {
  // Boxes to tick have a label each, so theirs is a group's name.
  const group = input.getAttribute('role') === 'group';
  if (group) input.setAttribute('aria-label', label);
  return el(group ? 'div' : 'label', { class: 'plugin-list-field' }, [
    el('span', { class: 'muted text-xs' }, label), input, about ? el('span', { class: 'muted text-xs' }, about) : null,
  ]);
};
const choice = (options, value) => el('select', { class: 'field-input', value }, options.map(([id, name]) => el('option', { value: id }, name)));

/** When, how many, as what and without what: `{ nodes, read }`. */
function optionFields(o) {
  const [when, form] = [choice(WHEN, o.when), choice(FORM, o.form)];
  const keep = el('input', { class: 'field-input', type: 'number', min: 1, max: KEEP_MAX, value: String(o.keep) });
  const kept = o.leave_out || [];
  let parts = null;
  const goes = el('div', {});
  // Until it's known what there is, what was left out stays so.
  const load = () => {
    goes.replaceChildren(el('p', { class: 'muted text-sm' }, 'Asking what there is to copy…'));
    return api.myData().then((d) => { parts = partsList(d.parts, kept); goes.replaceChildren(parts.node); })
      .catch((err) => goes.replaceChildren(failed('Couldn\'t read what there is to copy', err, load)));
  };
  load();
  return {
    nodes: [
      row('When', when),
      row('Days kept', keep, 'The last copy of each day is kept, of this many days that have one. Older ones are removed once a new one is whole.'),
      row('As', form, 'Either way it opens without palantarr, your saves as the emulators\' own files.'),
      goes,
    ],
    read: () => ({
      when: when.value, form: form.value, keep: Math.min(KEEP_MAX, Math.max(1, Math.round(Number(keep.value)) || o.keep)),
      leave_out: parts ? parts.read() : kept,
    }),
  };
}

/** The fields of `kind`, starting as `one` has them: `{ nodes, read }`. */
function linkFields(kind, one) {
  const set = one ? one.secrets : [];
  const inputs = new Map(kind.fields.map((f) => [f.id, settingInput(f, {
    value: one ? one.values[f.id] : f.default, placeholder: placeholder(f, set.includes(f.id), 'Set: leave empty to keep it'),
  })]));
  return {
    nodes: [
      kind.description ? el('p', { class: 'muted text-sm' }, kind.description) : null,
      ...kind.fields.map((f) => row(f.label + (f.required ? ' *' : ''), inputs.get(f.id), f.description)),
    ].filter(Boolean),
    read: () => filledIn(kind.fields, (f) => {
      const input = inputs.get(f.id);
      return [input.value, !!(input.validity && input.validity.badInput)];
    }, set),
  };
}

/** A form of `nodes` that `send`s, saying `doing` while it does, and what
 *  went wrong under it. */
function form(nodes, { label, doing, send, cancel }) {
  const said = el('div', { role: 'status' });
  const button = el('button', { class: 'btn btn-primary', type: 'submit' }, label);
  const submit = async (e) => {
    e.preventDefault();
    button.disabled = true;
    said.replaceChildren(el('p', { class: 'muted' }, doing));
    try {
      await send();
    } catch (err) {
      said.replaceChildren(failed('That didn\'t work', err));
    } finally { button.disabled = false; }
  };
  return el('form', { class: 'own-storage-form', onsubmit: submit }, [
    ...nodes, said,
    el('div', { class: 'flex gap-8 my-8' }, [button, el('button', { class: 'btn', type: 'button', onclick: cancel }, 'Cancel')]),
  ]);
}

const valuesOf = (fields) => {
  const { values, error } = fields.read();
  if (error) throw new Error(error);
  return values;
};

/** Every kind there is to link: `[{ offer, kind }]`. */
const kindsOf = (all) => all.offered.filter((o) => !o.not_ready).flatMap((offer) => offer.kinds.map((kind) => ({ offer, kind })));

/** Linking one: its kind, then what that asks for. */
function linkForm(all, done, cancel) {
  const kinds = kindsOf(all);
  const picked = choice(kinds.map(({ kind }, n) => [String(n), kind.label]), '0');
  const options = optionFields({ when: 'soon', keep: 7, form: 'files' });
  const box = el('div', {});
  let fields;
  const draw = () => { fields = linkFields(kinds[Number(picked.value)].kind); box.replaceChildren(...fields.nodes); };
  picked.addEventListener('change', draw);
  draw();
  return form([row('Where', picked), box, ...options.nodes], {
    label: 'Link', doing: 'Trying it: a small file is put there, read back and removed…', cancel,
    send: async () => {
      const { offer, kind } = kinds[Number(picked.value)];
      await api.linkStorage({ plugin: offer.plugin, kind: kind.id, values: valuesOf(fields), options: options.read() });
      toast('Linked');
      done();
    },
  });
}

/** Changing one: its options, and its sign-in where its plugin is there to try it. */
function changeForm(all, one, done, cancel) {
  const found = kindsOf(all).find(({ offer, kind }) => offer.plugin === one.plugin && kind.id === one.kind);
  const fields = found ? linkFields(found.kind, one) : { nodes: [] };
  const options = optionFields(one.options);
  const signIn = found ? el('details', { class: 'my-8', open: !!(one.failure && one.failure.refused) }, [
    el('summary', {}, 'Where it goes, and the sign-in'),
    el('p', { class: 'muted text-sm' }, 'If where it goes changes, its secrets are asked for again.'),
    ...fields.nodes,
  ]) : null;
  return form([...options.nodes, signIn].filter(Boolean), {
    label: 'Save', doing: 'Saving…', cancel,
    send: async () => {
      const values = signIn && signIn.open ? valuesOf(fields) : undefined;
      await api.changeStorage(one.id, { options: options.read(), ...(values ? { values } : {}) });
      toast('Saved');
      done();
    },
  });
}

/** The copies in `one`, each to bring back. */
function copiesList(one, work) {
  const box = el('div', {}, el('p', { class: 'muted' }, 'Looking in your storage…'));
  const draw = ({ copies }) => box.replaceChildren(copies.length
    ? el('ul', { class: 'own-storage-copies' }, copies.map((c) => el('li', { class: 'flex gap-8 items-center' }, [
      el('span', {}, [at(c.made_at), c.ours ? null : el('span', { class: 'muted text-sm' }, ' (made by another link)')].filter(Boolean)),
      el('button', {
        class: 'btn btn-xs', type: 'button',
        onclick: () => work(async (show) => broughtBack(await api.bringCopy(one.id, c.name, steps(show)))),
      }, 'Bring it back'),
    ])))
    : el('p', { class: 'muted' }, 'No whole copy is there yet.'));
  const load = () => api.storageCopies(one.id).then(draw)
    .catch((err) => box.replaceChildren(failed('Couldn\'t look in your storage', err, load)));
  load();
  return box;
}

/** What `one` is, how it went, and what can be done with it. */
function linkedBlock(all, one, { load, open, work }) {
  const name = Object.values(one.values).filter((v) => typeof v === 'string' && v && !v.includes('\n'));
  const about = [one.label, ...name.slice(0, 2)].join(' · ');
  const wrong = wentWrong(one);
  const running = one.running && el('div', { class: 'viewer-loading' }, [
    el('div', { class: 'viewer-loading-step' }, `${one.running.step}…`),
    el('progress', { class: 'viewer-progress', ...(one.running.of ? { max: one.running.of, value: one.running.done } : {}) }),
    one.running.of ? el('div', { class: 'muted text-xs' }, `${bytes(one.running.done)} of ${bytes(one.running.of)}`) : null,
  ]);
  const act = (label, onclick, more = {}) => el('button', { class: 'btn btn-xs', type: 'button', onclick, ...more }, label);
  const unlink = async () => {
    const sure = await confirmDialog(`Unlink ${one.label}?`, 'No more copies are made there, and its sign-in is forgotten. The copies already there stay: they\'re yours to keep or delete.');
    if (!sure) return;
    try { await api.unlinkStorage(one.id); toast('Unlinked'); } catch (err) { toast(`Not unlinked: ${err.message || err}`, true); }
    load();
  };
  const copy = async () => {
    try { await api.copyToStorage(one.id); } catch (err) { toast(`No copy was begun: ${err.message || err}`, true); }
    load();
  };
  return el('section', { class: 'own-storage-one', 'aria-label': one.label }, [
    el('strong', {}, about),
    el('p', { class: 'muted text-sm' }, `${WHEN.find(([id]) => id === one.options.when)[1]}, ${one.options.keep === 1 ? 'the last day' : `the last ${one.options.keep} days`} kept.`),
    running || el('p', {}, wentWell(one)),
    wrong && !running ? el('div', { class: 'notice' }, wrong) : null,
    el('div', { class: 'flex gap-8 my-8' }, [
      act('Copy now', copy, { disabled: !!one.running }),
      act('Copies…', () => open(copiesList(one, work))),
      act('Change…', () => open((close) => changeForm(all, one, () => { close(); load(); }, close))),
      act('Unlink', unlink),
    ]),
  ]);
}

/** Why nothing can be linked, or null when something can. */
function whyNot(all) {
  if (all.closed) return `Storage can't be linked: ${all.closed}.`;
  if (kindsOf(all).length) return null;
  const waits = all.offered.filter((o) => o.not_ready).map((o) => `${o.name}: ${o.not_ready}`);
  if (waits.length) return waits.join(' ');
  return 'No plugin here reaches storage of your own: an admin can add one under Plugins.';
}

/** The card: each storage linked, and linking another. */
export function ownStorageCard(card) {
  const [list, opened, came] = [el('div', {}), el('div', {}), el('div', { role: 'status' })];
  let timer = null;
  const close = () => opened.replaceChildren();
  // A form, or the copies: one open at a time.
  const open = (what) => opened.replaceChildren(typeof what === 'function' ? what(close) : what);
  const work = async (what) => {
    const line = el('p', { class: 'muted' }, 'Starting…');
    came.replaceChildren(line);
    try {
      came.replaceChildren(...await what((step) => { line.textContent = step; }));
    } catch (err) {
      came.replaceChildren(failed('It didn\'t finish', err, () => work(what)));
    }
  };
  const draw = (all) => {
    const not = whyNot(all);
    list.replaceChildren(...[
      ...all.linked.map((one) => linkedBlock(all, one, { load, open, work })),
      ...all.unasked.map((f) => el('div', { class: 'notice' }, `${f.plugin} couldn't say what it reaches: ${f.error}`)),
      not ? el('p', { class: 'muted' }, not) : el('button', {
        class: 'btn', type: 'button', onclick: () => open((shut) => linkForm(all, () => { shut(); load(); }, shut)),
      }, all.linked.length ? 'Link another…' : 'Link storage…'),
    ]);
    clearTimeout(timer);
    // Only while someone looks: the server goes on by itself.
    const running = all.linked.some((one) => one.running);
    if ((running || all.offered.some((o) => o.not_ready)) && !isDemo()) {
      timer = setTimeout(() => { if (list.isConnected) load(); }, running ? LOOK_MS : READY_MS);
    }
  };
  const load = () => api.ownStorage().then(draw)
    .catch((err) => list.replaceChildren(failed('Couldn\'t read what you\'ve linked', err, load)));
  list.append(el('p', { class: 'muted' }, 'Asking what can be linked…'));
  load();
  return card('Copies in your own storage',
    el('p', { class: 'muted' }, 'All of the above, copied by itself to storage that\'s yours, so you keep it if this server goes away. Only you see or change this.'),
    el('p', { class: 'muted text-sm' }, 'Copies are ordinary files: whoever can open the storage can read them, and so can you, without palantarr. Where a kind of storage offers to encrypt them, that\'s off until you choose it.'),
    list, opened, came);
}
