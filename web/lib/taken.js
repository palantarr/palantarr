// The plugins a device takes from the server it follows and runs itself, so
// their screens open with that server out of reach (`plugins` in GET
// /api/v1/sync/status): how that goes, in setup's last step and Settings.
// The device's server does the work; the page says how far it is, and
// Retry asks for it again. One the server only offers is the user's to
// install, update and remove here.

import { api } from './api.js';
import { confirmDialog } from './dialogs.js';
import { bytes, el } from './el.js';

/** How often one under way is asked about. */
const POLL_MS = 1000;
/** How often the server not answering yet is. */
const WAITING_MS = 3000;

/** "a, b and c". */
const listed = (names) => (names.length < 2 ? names.join('') : `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}`);

/** One under way, in words. */
function under(p) {
  const { step, done_bytes: done, total_bytes: total } = p.progress;
  const far = total && step === 'Fetching' ? `: ${bytes(done)} of ${bytes(total)} (${Math.floor((100 * done) / total)}%)` : '';
  return `${step} ${p.name}${far}…`;
}

/** That `p`, installed here, is for other programs' files, which this
 *  device hides from the app: it does nothing for them, nor could say so. */
const blind = (p) => `${p.name} can't see other programs' files on this device, so what they save isn't kept or sent. Remove it here.`;

/** What a plugin only offered is here and there, each line with what the
 *  user can do (`does`: `{ what, plugin, name }`), unless it's under way. */
function askedFor(p) {
  if (p.progress && !p.progress.error) return [];
  const line = (tone, text, what) => ({ tone, text, of: p.plugin, does: { what, plugin: p.plugin, name: p.name } });
  if (p.running && p.files_hidden) return [line('red', blind(p), 'Remove')];
  const here = p.running ? [line('green', `${p.name} is installed here.`, 'Remove')] : [];
  if (!p.offered) return here;
  return [...here, p.running ? line('unknown', `Your server has another version of ${p.name}.`, 'Update')
    : line('unknown', `${p.name} is on your server, and isn't on this device unless you install it.`, 'Install')];
}

/** The plugins the user installed here from that server, as one string. */
export const installedHere = (s) => ((s && s.plugins && s.plugins.items) || []).filter((p) => p.on_request && p.running).map((p) => p.plugin).join(' ');

/** What there is to say of those installed here for files this device hides,
 *  '' for none. */
export const filesHidden = (s) => ((s && s.plugins && s.plugins.items) || []).filter((p) => p.running && p.files_hidden).map(blind).join(' ');

/** The status `s` as lines, each `{ tone, text, of }` (a doctor dot's tone;
 *  `of`, the plugin it's about, if one),
 *  whether to offer Retry, and `again`: when to ask again, or 0. */
export function takenLines(s) {
  const { asked = false, items = [], problem = null } = (s && s.plugins) || {};
  if (!s || !s.following) return { lines: [], retry: false, again: 0 };
  const busy = items.filter((p) => p.progress && !p.progress.error);
  const failed = items.filter((p) => p.progress && p.progress.error);
  const ready = items.filter((p) => p.running && !p.on_request);
  const lines = [];
  if (ready.length) lines.push({ tone: 'green', text: `Ready for offline: ${listed(ready.map((p) => p.name))}.` });
  for (const p of busy) lines.push({ tone: 'unknown', text: under(p), of: p.plugin });
  for (const p of failed) {
    lines.push({ tone: 'red', of: p.plugin, text: `Couldn't get ${p.running ? `the new ${p.name} (the one here still works)` : p.name}: ${p.progress.error}.` });
  }
  lines.push(...items.filter((p) => p.on_request).flatMap(askedFor));
  if (problem) lines.push({ tone: 'red', text: `Not every page is ready for offline: ${problem}.` });
  // With some here, the server being away is the sync's to say.
  const stopped = !asked && !problem && !ready.length && (s.error || s.sign_in);
  if (stopped) lines.push({ tone: 'red', text: `Pages for offline wait for your server: ${s.error || 'sign in again'}.` });
  else if (!asked && !problem && !ready.length) lines.push({ tone: 'unknown', text: 'Asking your server which pages work offline…' });
  else if (!lines.length) lines.push({ tone: 'unknown', text: 'Your server has no pages that work offline.' });
  const waiting = !asked && !problem && !s.error;
  return { lines, retry: !!(failed.some((p) => !p.on_request) || problem || stopped), again: busy.length ? POLL_MS : waiting ? WAITING_MS : 0 };
}

/** The lines, kept up to date while there's something under way, with Retry
 *  where something failed, and what's the user's to do; `changed` is called
 *  as one the user installs or removes has come or gone. The focus stays by
 *  the plugin whose button was pressed, as its lines are drawn again.
 *  `again()` on it asks anew: the server answers now, say. */
export function takenPanel({ status = api.syncStatus, now = api.syncNow, take = api.takePlugin, remove = api.removePlugin, confirm = confirmDialog, changed = () => {} } = {}) {
  const panel = el('div', { class: 'server-status-list mb-12', 'aria-live': 'polite' });
  const row = ({ tone, text, of = '', does }) => el('div', { class: 'server-status', tabindex: '-1', 'data-of': of }, [el('span', { class: 'doctor-dot ' + tone }), el('span', {}, text), does ? act(does) : null].filter(Boolean));
  // The plugin the focus was by ('' for Retry), while it's by none now.
  let by = null;
  const parts = () => [...panel.children].flatMap((c) => [...c.children].filter((x) => x.dataset.of != null).concat(c));
  const nowhere = () => !document.activeElement || document.activeElement === document.body;
  /** The focus put back by it: on its button, else its line. */
  const back = () => {
    if (by === null || !nowhere()) return;
    const its = parts().filter((x) => x.dataset.of === by);
    const at = its.find((x) => x.tagName === 'BUTTON') || its[0] || parts()[0];
    if (at) at.focus();
  };
  const draw = (...rows) => {
    const on = parts().find((x) => x === document.activeElement);
    if (on) by = on.dataset.of;
    else if (!nowhere()) by = null;
    panel.replaceChildren(...rows);
    back();
  };
  const removing = async (plugin, name) => {
    const yes = await confirm(`Remove ${name}?`, 'Its settings here go with it. Your own files stay.');
    by = plugin;
    if (yes) ask(() => remove(plugin).then(status), { text: 'Removing it…', of: plugin });
    else back();
  };
  const act = ({ what, plugin, name }) => el('button', {
    class: 'btn btn-xs', type: 'button', 'data-of': plugin,
    onclick: () => (what === 'Remove' ? removing(plugin, name) : ask(() => take(plugin), { text: 'Asking your server for it…', of: plugin })),
  }, what);
  const button = () => el('button', { class: 'btn btn-xs', type: 'button', 'data-of': '', onclick: () => ask(now, { text: 'Trying again…' }) }, 'Retry');
  // One round of asking at a time: a newer one ends the one before.
  let round = 0;
  let here = null;
  const ask = (call, what) => {
    round += 1;
    const mine = round;
    if (what) draw(row({ tone: 'unknown', ...what }));
    call().then((s) => {
      if (mine !== round) return;
      const before = here;
      here = installedHere(s);
      if (before !== null && before !== here) changed();
      const { lines, retry, again } = takenLines(s);
      draw(...lines.map(row), ...(retry ? [button()] : []));
      if (again) setTimeout(() => { if (mine === round && panel.isConnected) ask(status); }, again);
    }, (err) => {
      if (mine !== round) return;
      console.error('How the pages for offline go couldn\'t be read', err);
      draw(row({ tone: 'red', text: `How the pages for offline go couldn't be read: ${err.message}.` }), button());
    });
  };
  ask(status, { text: 'Asking what works offline here…' });
  panel.again = () => ask(status);
  return panel;
}
