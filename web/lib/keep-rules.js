// The user's rules for what a device keeps offline without being asked:
// what they asked for as it arrives, and what they tagged, under a limit.
// The device's server follows them (`PUT /api/v1/kept/rules`); here they're
// set, and what they did and passed over is said.

import { api } from './api.js';
import { ago, el, failed, suggest } from './dom.js';

const GIB = 2 ** 30;
/** The user's tags offered at once as one is typed. */
const OFFERED = 8;

/** Whether any of `rules` keeps anything. */
export const anyRule = (rules) => !!(rules && (rules.requested || (rules.tags || []).length));

/** The tags in `text`, comma-separated, each once, ignoring case. */
export function tagsIn(text) {
  const tags = text.split(',').map((t) => t.trim()).filter(Boolean);
  return tags.filter((t, n) => tags.findIndex((x) => x.toLowerCase() === t.toLowerCase()) === n);
}

/** The limit typed in GiB as bytes; null for one that isn't a size. */
export function limitIn(text) {
  const n = Number(text);
  return text.trim() !== '' && Number.isFinite(n) && n > 0 ? Math.round(n * GIB) : null;
}

/** What saving `now` in place of `was` leads to. */
export function savedLine(was, now) {
  const rules = anyRule(now) ? 'Saved: followed at the next sync.' : 'Saved: the rules are off. What they kept stays until you remove it.';
  const again = !!was.converted !== now.converted ? ' What your server can convert is fetched again at the next sync; the copy here plays until then.' : '';
  const kinds = (r) => [...(r.leave_out || [])].map((k) => k.toLowerCase()).sort().join();
  const files = kinds(was) !== kinds(now) ? ' A title with files this changes is fetched again at the next sync.' : '';
  return rules + again + files;
}

/** What the rules wait for on this network, `metered` as the app said it. */
export function networkLine(metered) {
  if (metered === true) return "It's metered now: the rules wait.";
  if (metered === false) return "It isn't metered now.";
  return "This device doesn't say whether its network is metered: the rules don't wait for one that isn't.";
}

/** The input for tags, suggesting the user's own for the one being typed. */
function tagsInput(tags) {
  const input = el('input', { class: 'field-input', type: 'text', placeholder: 'holiday, to watch', value: tags.join(', ') });
  let mine = [];
  api.userTags().then((answer) => { mine = (answer && answer.tags) || []; }, (err) => {
    console.error('Your tags couldn\'t be read, so none are suggested', err);
  });
  const typed = () => input.value.slice(input.value.lastIndexOf(',') + 1).trim().toLowerCase();
  const offered = (_, asked) => {
    const [word, had] = [typed(), tagsIn(input.value).map((t) => t.toLowerCase())];
    if (!word && !asked) return [];
    return mine.filter((t) => !had.includes(t.toLowerCase()) && t.toLowerCase().includes(word)).slice(0, OFFERED).map((t) => ({ label: t }));
  };
  const box = suggest(input, offered, (o) => {
    const before = input.value.slice(0, input.value.lastIndexOf(',') + 1);
    input.value = `${before}${before ? ' ' : ''}${o.label}, `;
  });
  return { input, box };
}

/** The rules as a form, saved together; `saved(list)` is told what the
 *  device keeps after. */
export function rulesForm(rules, metered, saved) {
  const tick = (on) => el('input', { type: 'checkbox', checked: on });
  const requested = tick(rules.requested);
  const unmetered = tick(rules.unmetered_only);
  const converted = tick(rules.converted);
  const leaveOut = el('input', { class: 'field-input', type: 'text', placeholder: 'nothing', value: (rules.leave_out || []).join(', ') });
  const tags = tagsInput(rules.tags || []);
  const limit = el('input', { class: 'field-input field-compact limit-input', type: 'number', min: '1', step: 'any', value: String(Math.round((rules.limit_bytes / GIB) * 10) / 10) });
  const said = el('div', { role: 'status' });
  let before = rules;
  const save = async () => {
    const limitBytes = limitIn(limit.value);
    if (!limitBytes) {
      said.replaceChildren(el('span', { class: 'text-xs' }, 'The limit is a number of GiB, more than 0.'));
      limit.focus();
      return;
    }
    said.replaceChildren(el('span', { class: 'muted text-xs' }, 'Saving…'));
    const now = { requested: requested.checked, tags: tagsIn(tags.input.value), limit_bytes: limitBytes, unmetered_only: unmetered.checked, converted: converted.checked, leave_out: tagsIn(leaveOut.value) };
    try {
      const list = await api.keepRules(now);
      said.replaceChildren(el('span', { class: 'muted text-xs' }, savedLine(before, now)));
      before = now;
      saved(list);
    } catch (err) {
      said.replaceChildren(failed("Couldn't save the rules", err, save));
    }
  };
  const line = (...parts) => el('label', { class: 'row static tight' }, parts);
  return el('form', { onsubmit: (e) => { e.preventDefault(); return save(); } }, [
    el('h3', {}, 'Keep without asking'),
    line(requested, el('span', {}, 'What I asked for, as it arrives')),
    line(el('span', {}, "What's tagged"), tags.box),
    line(el('span', {}, 'All that\'s kept takes at most'), limit, el('span', {}, 'GiB')),
    el('p', { class: 'muted text-xs' }, 'To stay under it, what a rule kept goes, the least lately opened first. What you keep yourself counts, and is never removed.'),
    line(unmetered, el('span', {}, 'Only on a network that isn\'t metered')),
    el('p', { class: 'muted text-xs' }, networkLine(metered)),
    line(converted, el('span', {}, 'Keep titles converted, where your server can')),
    el('p', { class: 'muted text-xs' }, "For a device that can't play every file. Applies to all that's kept: what's here already is fetched again. Converting takes your server a while."),
    line(el('span', {}, 'Leave out files marked'), leaveOut),
    el('p', { class: 'muted text-xs' }, "The words a title's page puts beside its files, with commas between: copy, update. Applies to all that's kept, and to the folders plugins copy it to."),
    el('div', { class: 'inline-flex gap-6 items-center' }, [el('button', { class: 'btn btn-xs', type: 'submit' }, 'Save'), said]),
  ]);
}

/** What the rules passed over and why, and what they did lately, off `list`
 *  (api.kept()); nothing where there's none. */
export function rulesSaid(list) {
  const row = (title, text) => el('div', { class: 'row static tight kept-row' }, [
    el('span', { class: 'row-title text-sm' }, title),
    el('span', { class: 'row-meta muted text-xs' }, text),
  ]);
  const block = (summary, rows) => (rows.length
    ? [el('details', { class: 'mt-6' }, [el('summary', {}, summary), el('div', { class: 'rows' }, rows)])]
    : []);
  const passed = (list.passed_over || []).map((p) => row(p.title, p.why));
  const did = (list.did || []).map((d) => row(d.title, `${d.what} · ${ago(d.at)}`));
  return [...block(`Not kept by your rules (${passed.length})`, passed), ...block('What the rules did', did)];
}
