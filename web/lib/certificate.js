// A server whose certificate the device doesn't trust, and what the user
// said of it (`trust`, as the app keeps it beside the server): `authority`,
// one whose certificate they gave; `certificates`, those to take as they
// are, by the host that showed each; or `unchecked`. What the device trusts
// is always taken first. The words and the mark, for setup, Settings and
// the server's own page.

import { chooseServer, onShellHome, shellHome } from './api.js';
import { el } from './el.js';
import { readAddress } from './setup-find.js';

const KEY = 'palantarr.unchecked';

/** Whether anything was said of it. */
export const trusts = (trust) => !!(trust && (trust.authority || trust.unchecked || Object.keys(trust.certificates || {}).length));

/** `trust` with `authority`, as PEM. */
export const withAuthority = (trust, authority) => ({ ...checked(trust), authority });

/** `trust` with the one certificate `shown`, in place of the one its host
 *  showed before. */
export const withExactly = (trust, shown) => ({ ...checked(trust), certificates: { ...trust?.certificates, [shown.host]: shown.sha256 } });

function checked(trust) {
  const { unchecked, ...rest } = trust || {};
  return rest;
}

/** Whether its host showed another certificate when it was trusted. */
export const changed = (trust, shown) => !!(shown && trust?.certificates?.[shown.host] && trust.certificates[shown.host] !== shown.sha256);

/** What was said of the server at the address `text`: in setup's `state`,
 *  or kept on the `device`. Nothing of one server is said of another. */
export function trustFor(text, state, device) {
  const host = readAddress(text)?.host;
  const of = [[state.address, state.trust], [device?.server, device?.trust]];
  return of.find(([address, trust]) => trust && host && readAddress(address)?.host === host)?.[1] || {};
}

/** What the app starts setup at, for a `device` whose server showed a
 *  certificate that isn't trusted. */
export const refusedAt = (device, shown) => ({
  step: 'problem', problem: 'certificate', address: device.server, host: new URL(device.server).host, server: null, profile: device.profile, trust: device.trust || {}, shown,
});

/** A certificate, as it's told from another: `{ name, issuer, expires, sha256 }`. */
export function certificateCard({ name, issuer, expires, sha256 }) {
  const row = (label, value, mono) => (value ? [el('dt', {}, label), el('dd', mono ? { class: 'setup-print' } : {}, value)] : []);
  return el('dl', { class: 'setup-certificate' }, [
    ...row('Name', name),
    ...row('Signed by', issuer),
    ...row('Good until', expires && new Date(expires).toLocaleDateString(undefined, { dateStyle: 'long' })),
    ...row('SHA-256', (sha256.match(/../g) || []).join(':').toUpperCase(), true),
  ]);
}

/** What not checking means, while it's on for the server at `host()`. */
export function uncheckedNotice(trust, host) {
  if (!trust?.unchecked) return null;
  return el('p', { class: 'notice unchecked', role: 'alert' }, `${host()}'s certificate isn't checked. Anyone on the way can pose as it, read what you send and change what you see.`);
}

/** The mark on a server that isn't checked, over every page of it, unless
 *  the app's window marks it itself. */
export function markUnchecked(host) {
  if (window.__PALANTARR_SHELL__?.marks) return;
  if (document.getElementById('unchecked-mark')) return;
  document.body.classList.add('unchecked-server');
  document.body.append(el('button', {
    id: 'unchecked-mark', type: 'button', onclick: chooseServer, title: "Anyone on the way can pose as this server, read what you send and change what you see. Change it under the server's address, Advanced.",
  }, `\u26a0 Certificate not checked: ${host}`));
}

/** In a server's own page: the mark, where the app said so as it opened it
 *  (`?unchecked=`, dropped from the address), for as long as the app is open. */
export function uncheckedFromAddress() {
  const at = new URL(location.href);
  const said = at.searchParams.get('unchecked');
  let on = said === 'on';
  try {
    if (said !== null) sessionStorage.setItem(KEY, said);
    on = sessionStorage.getItem(KEY) === 'on';
  } catch { /* told: storage blocked, so for this page only */ }
  if (said !== null) {
    at.searchParams.delete('unchecked');
    history.replaceState(null, '', at);
  }
  if (on && shellHome() && !onShellHome()) markUnchecked(location.host);
}
