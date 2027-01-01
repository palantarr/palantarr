// The admin's card for the address large media comes by: what goes there,
// what happens out of reach, and whether this device gets to it. The address
// itself is the deployment's, with its certificate and its route.

import { api } from './api.js';
import { el, failed, toast } from './dom.js';
import { notSaved } from './failures.js';
import { forgetMediaAddress, mediaRule, usable } from './media-address.js';

const GOES = [['by_size', 'By its size'], ['app', "Always the app's address"], ['media', 'Always the media address']];
const OUT = [['say', 'Say so'], ['app', "Use the app's address"]];

const SETS = { certificates: 'its certificates', from_mb: 'the size', types: 'the media types', out_of_reach: 'what happens out of reach' };

const choice = (choices, now, label, locked) => el('select', { class: 'field-input', 'aria-label': label, disabled: locked ? '' : null },
  choices.map(([id, words]) => el('option', { value: id, selected: id === now ? '' : null }, words)));
const field = (label, input) => el('label', { class: 'field' }, [el('span', { class: 'muted' }, label), input]);

/** Tries the address from this device, saying what came of it. */
function tryButton(rule) {
  const said = el('span', { class: 'muted text-sm', role: 'status' });
  const btn = el('button', {
    type: 'button',
    class: 'btn btn-xs',
    onclick: async () => {
      btn.disabled = true;
      said.textContent = `Trying ${rule.address}…`;
      forgetMediaAddress();
      try {
        const got = await usable({ url: `${rule.address}/` }, async () => ({ url: '/' }));
        said.textContent = got.url.startsWith(rule.address) ? 'This device gets to it.' : "This device can't get to it: the app's address is used.";
      } catch (e) {
        said.textContent = e.message;
      } finally {
        btn.disabled = false;
      }
    },
  }, 'Try it from here');
  return el('div', { class: 'flex gap-10 items-center my-8' }, [btn, said]);
}

/** The form for `rule`, each of `types` ({ id, name }) with its own choice. */
function form(rule, types, redraw) {
  const locked = (name) => rule.set_by_deployment.includes(name);
  const size = el('input', { type: 'number', min: '0', step: '1', class: 'field-input', value: String(rule.from_mb), disabled: locked('from_mb') ? '' : null });
  const prints = el('textarea', { class: 'field-input', rows: '2', spellcheck: 'false', disabled: locked('certificates') ? '' : null }, rule.certificates.join('\n'));
  const out = choice(OUT, rule.out_of_reach, 'When it can’t be reached', locked('out_of_reach'));
  const each = types.map((t) => [t, choice(GOES, rule.types[t.id] || 'by_size', t.name, locked('types'))]);
  const save = el('button', {
    type: 'button',
    class: 'btn btn-primary',
    onclick: async () => {
      save.disabled = true;
      // A type not shown now (its plugin is away) keeps its choice.
      const chosen = { ...rule.types, ...Object.fromEntries(each.map(([t, pick]) => [t.id, pick.value])) };
      try {
        const saved = await api.saveMediaAddress({
          certificates: prints.value.split(/[\s,]+/).filter(Boolean),
          from_mb: Math.max(0, Math.floor(Number(size.value) || 0)),
          types: Object.fromEntries(Object.entries(chosen).filter(([, how]) => how !== 'by_size')),
          out_of_reach: out.value,
        });
        forgetMediaAddress();
        toast('Media address saved');
        redraw(saved);
      } catch (err) {
        toast(notSaved(err), true);
      } finally {
        save.disabled = false;
      }
    },
  }, 'Save');
  const names = rule.set_by_deployment.map((name) => SETS[name]).filter(Boolean);
  return [
    el('p', { class: 'muted mt-0' }, `Large files and streams come from ${rule.address}, not through the app's address. The deployment sets it${names.length ? `, and ${names.join(', ')}` : ''}.`),
    tryButton(rule),
    field('From what size, in MB (0: every file)', size),
    ...each.map(([t, pick]) => field(t.name, pick)),
    field('When it can’t be reached', out),
    field('Its certificates’ SHA-256, one a line: the apps trust these there, and no others. None: what the device trusts', prints),
    el('div', { class: 'mt-10' }, save),
  ];
}

/** The card, drawn by `card` (lib/settings.js), for the media `types` there are. */
export function mediaAddressCard(card, types) {
  const box = el('div', {}, el('div', { class: 'muted text-sm' }, 'Loading the media address…'));
  const draw = (rule) => box.replaceChildren(...(rule.address
    ? form(rule, types, draw)
    : [el('p', { class: 'muted mt-0' }, "None: films and other large files come through the app's address. A deployment gives them one of their own with PALANTARR_MEDIA_ADDRESS.")]));
  const load = () => mediaRule().then(draw).catch((e) => box.replaceChildren(failed("Couldn't load the media address", e, load)));
  load();
  return card('Media address', box);
}
