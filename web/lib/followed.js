// A device's server following another shows that server's plugins' screens
// too: which plugins those are (`runs_on`, in `GET /api/v1/plugins`), and
// what's shown of one that couldn't load. Its host asks the server, not
// this device (lib/host.js, `there`).

import { el } from './dom.js';
import { failed } from './el.js';

/** The plugins of `plugins` running here, not on a server followed. */
export const runHere = (plugins) => (plugins || []).filter((p) => !p.runs_on);

/** The address of the server followed that runs plugin `id`; null for one
 *  running here, or known nowhere. */
export function runsOn(plugins, id) {
  const p = (plugins || []).find((x) => x.id === id);
  return (p && p.runs_on) || null;
}

/** A server's address as it's said: its host. */
export function hostOf(address) {
  try { return new URL(address).host; } catch { return String(address || ''); }
}

/** The plugins of the server followed as the Plugins page lists them, each
 *  drawn by `link`, one that's off there said to be (its details say who can
 *  turn it on); [] for none. */
export function onServer(plugins, link) {
  const theirs = (plugins || []).filter((p) => p.runs_on);
  if (!theirs.length) return [];
  return [`On ${hostOf(theirs[0].runs_on)}: `, ...theirs.flatMap((p, i) => [i ? ', ' : '', link(p), p.off ? ' (off)' : ''])];
}

/** What a small widget of `name`'s that couldn't be filled shows, with
 *  Retry: in short when it needs its server, all of it on hover. */
export function widgetFailed(name, err, retry) {
  console.error(`${name}: a widget couldn't be filled`, err);
  const why = String((err && err.message) || err);
  const text = err && err.needsServer ? `Needs ${hostOf(err.needsServer)}` : `${name}: ${why}`;
  return el('div', { class: 'notice', title: why }, [`${text} `, el('button', { class: 'btn btn-xs', type: 'button', onclick: retry }, 'Retry')]);
}

/** What a part of a page (`title`, a plugin's own) that couldn't load shows,
 *  with Retry: a line when it needs its server, the rest of the page being
 *  what was asked for; else `message` and why. */
export function partFailed(title, message, err, retry) {
  if (!err || !err.needsServer) return failed(message, err, retry);
  console.error(`${title} needs ${err.needsServer}:`, err);
  const host = hostOf(err.needsServer);
  const why = err.signIn ? `${title} needs you signed in to ${host} again: Settings, This device.` : `${title} needs ${host}, which can't be reached.`;
  return el('div', { class: 'muted text-sm', role: 'status' }, [`${why} `, el('button', { class: 'btn btn-xs', type: 'button', onclick: retry }, 'Retry')]);
}

/** The service through which a plugin here may read the kept files. */
const KEPT_FILES = 'kept.files';

/** What's said, given why (`err`), of `title`, kept here, whose `viewer`'s
 *  screen needs its server: its files are here, what opens them isn't; and
 *  which of `plugins` here can hand them to other programs. */
export function keptButNotOpened(title, viewer, plugins) {
  const by = runHere(plugins).filter((p) => (p.needs || []).some((n) => n.capability === KEPT_FILES)).map((p) => p.name);
  return ({ needsServer, signIn }) => [
    `${title} is kept on this device, but ${viewer}, which opens it, runs on ${hostOf(needsServer)}. That `,
    signIn ? "wants you to sign in again (Settings, This device), so it can't be opened here until you do."
      : "can't be reached, so it can't be opened here until it's back.",
    by.length ? ` ${by.join(' or ')} can copy its files to a folder on this device, for other programs.` : '',
  ].join('');
}

/** What a screen (`title`) that couldn't load shows, with Retry: that it
 *  needs its server, and what still works, when that's why (`err` from
 *  lib/api.js), or what `kept` (keptButNotOpened's) says of the title it was
 *  to open; else `message` and why. */
export function screenFailed(title, message, err, retry, kept = null) {
  if (!err || !err.needsServer) return failed(message, err, retry);
  console.error(`${title} needs ${err.needsServer}:`, err);
  return el('div', { class: 'empty-state', role: 'status' }, [
    el('h3', {}, `${title} needs ${hostOf(err.needsServer)}`),
    el('div', {}, kept ? kept(err) : `${err.message}.`),
    el('div', { class: 'mt-12' }, el('button', { class: 'btn', type: 'button', onclick: retry }, 'Retry')),
  ]);
}
