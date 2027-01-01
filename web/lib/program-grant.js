// Approving a plugin's program (its `runs.<program>` grant): it runs only on
// a server on the user's own machine (the desktop app's), at the path an
// admin gives here, or, where the program declares a download for that
// machine and no path is given, as the server fetches, checks and keeps it.
// On Android (the view's `apps`) a program is the app it declares: approved
// as installed, its package and signing certificate pinned.
//
// A plugin's file set (`fetches.<set>`) runs nowhere: approved on any server,
// which then fetches each file as the plugin first needs it.

import { api, isDesktop } from './api.js';
import { confirmDialog } from './dialogs.js';
import { el, toast } from './dom.js';
import { bytes } from './el.js';
import { notSaved } from './failures.js';

const PINNED = /^(runs|fetches)\./;

/** Whether grant `g` is a program's or a file set's: approved as it's
 *  declared, with a control of its own. */
export const isPinned = (g) => PINNED.test(g.capability);

/** What the plugin calls it. */
const nameOf = (g) => g.capability.replace(PINNED, '');

/** What approving program grant `g` without a path does, where it declares
 *  a download for the server's machine: its source and size, and the
 *  member unpacked where it's an archive; '' where it declares none. */
export function downloadNote(g) {
  const d = g.download;
  if (!d) return '';
  const size = bytes(d.size);
  const from = `${d.url}${size ? ` (${size})` : ''}`;
  if (d.member) return `Or leave the path empty: palantarr fetches ${from}, checks its SHA-256 and keeps ${d.member} from it`;
  const name = nameOf(g);
  return `Or leave the path empty: palantarr fetches ${name} from ${from}, checks its SHA-256 and keeps it`;
}

/** What approving file set grant `g` lets the server fetch. */
export function filesNote(g) {
  const { count, size, from, changed } = g.files;
  const many = count !== 1;
  return `${changed ? 'Changed since it was approved. ' : ''}${count} ${many ? 'files' : 'file'}, ${bytes(size)}${many ? ' in all' : ''}, `
    + `from ${from.join(', ')}: palantarr fetches ${many ? 'each' : 'it'} when first needed and checks its SHA-256`;
}

/** Why grant `g` can't be approved on this server (`view`, the
 *  grants' answer), inside the app (`inApp`) or not; null if it can. */
export function unapprovable(g, view, inApp) {
  if (g.files) return null;
  if (!view.launcher) {
    return inApp ? 'This server runs no programs: connect keeping a copy on this device to run them here'
      : 'Only the desktop and Android apps run programs';
  }
  if (view.apps && !g.package) return 'It declares no Android app: it runs on desktops only';
  return null;
}

/** What approving app grant `g` (Android) pins. */
export function appNote(g) {
  return `Approving pins ${g.package} as installed: its signing certificate`;
}

/** A program's or file set's control: its path (on Android, its app) and Approve,
 *  or Revoke once approved; where it can't be approved here, why not.
 *  `view` is the grants' answer; `done()` after each change. */
export function programControl(g, view, done) {
  const why = unapprovable(g, view, isDesktop());
  if (why) return el('span', { class: 'muted text-xs' }, why);
  const name = nameOf(g);
  if (g.effective_allowed) {
    const revoke = el('button', { class: 'btn btn-xs', type: 'button' }, 'Revoke');
    revoke.addEventListener('click', () => decide(revoke, g, false, null, `${name} revoked`, done));
    return revoke;
  }
  if (g.files || view.apps) {
    const approve = el('button', { class: 'btn btn-xs', type: 'button' }, 'Approve');
    approve.addEventListener('click', () => decide(approve, g, true, null, `${g.files ? name : g.package} approved`, done));
    const note = g.files ? filesNote(g) : appNote(g);
    return el('span', { class: 'flex flex-col gap-6' }, [approve, el('span', { class: 'muted text-xs' }, note)]);
  }
  const path = el('input', {
    class: 'field-input', type: 'text', autocomplete: 'off', value: g.path || '',
    placeholder: `Where ${name} is on this machine`, 'aria-label': `${name}: its path on this machine`,
  });
  const approve = el('button', { class: 'btn btn-xs', type: 'button' }, 'Approve');
  approve.addEventListener('click', () => {
    const at = path.value.trim();
    if (at) return decide(approve, g, true, at, `${name} approved at ${at}`, done);
    if (!g.download) {
      toast(`Give ${name}'s path on this machine first`, true);
      path.focus();
      return;
    }
    approve.textContent = `Fetching ${name}${g.download.size ? ` (${bytes(g.download.size)})` : ''}…`;
    decide(approve, g, true, null, `${name} fetched, checked and approved`, done);
  });
  const note = downloadNote(g);
  const row = el('span', { class: 'inline-flex gap-6 items-center' }, [path, approve]);
  return note ? el('span', { class: 'flex flex-col gap-6' }, [row, el('span', { class: 'muted text-xs' }, note)]) : row;
}

/** Asks an admin, as something of `plugin`'s is opened, for the file sets
 *  it still waits for (none revoked: that was a decision), and approves
 *  each on yes. Throws on no, naming what's missing. */
export async function approveFiles(plugin, ask = confirmDialog) {
  const { grants } = await api.brokerGrants();
  for (const g of (grants || []).filter((g) => g.consumer === plugin && g.files && !g.effective_allowed && g.approved !== false)) {
    const who = g.consumer_name || g.consumer;
    if (!await ask(`${who} needs to download something first`, `${g.reason || nameOf(g)}\n\n${filesNote(g)}.`, 'Approve')) {
      throw new Error(`its download (${nameOf(g)}) isn't approved`);
    }
    await api.setBrokerGrant(g.consumer, g.capability, true);
  }
}

async function decide(button, g, approved, path, said, done) {
  button.disabled = true;
  try {
    await api.setBrokerGrant(g.consumer, g.capability, approved, path);
    toast(`${g.consumer_name || g.consumer}: ${said}`);
  } catch (e) {
    console.error(`${g.consumer} ${g.capability}`, e);
    toast(notSaved(e), true);
  }
  button.disabled = false;
  await done();
}
