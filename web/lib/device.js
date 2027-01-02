// What this device is, inside the app: its own server, or a client of a
// server elsewhere. The app (desktop and Android) keeps the choice in its
// data folder and answers on an endpoint of its own on loopback, told to its
// own pages only (`__PALANTARR_SHELL__.device`: its address and a token).
// iOS has none: it's a client, its server remembered here.

import { reachable } from './api.js';

const PHONE_SERVER_KEY = 'palantarr.shell.server';
const PHONE_PROFILE_KEY = 'palantarr.shell.profile';
const TOKEN_HEADER = 'x-palantarr-device-token';

function endpoint() {
  return (typeof window !== 'undefined' && window.__PALANTARR_SHELL__?.device) || null;
}

const kept = (key) => { try { return localStorage.getItem(key) || null; } catch { return null; } }; // told: storage blocked, so nothing kept

/** `{ mode: 'server' | 'client' | null, server, profile, keep_copy, local,
 *  offers, suggests, problem, begins_again, login, trust }`: null until chosen; `profile` the
 *  frontend it opens there; `local` the device's own server when it's
 *  running (the server, or a client keeping a copy of its server);
 *  `suggests` what suits the device; `login` how signing in to one goes
 *  (signInTo), never a token. */
export async function readDevice() {
  const at = endpoint();
  if (!at) {
    const [server, profile] = [PHONE_SERVER_KEY, PHONE_PROFILE_KEY].map(kept);
    return { mode: server ? 'client' : null, server, profile, local: null, offers: ['client'], problem: null };
  }
  return call(at, 'GET');
}

/** Chooses `{ mode: 'server' }` or `{ mode: 'client', server, keep_copy, profile, trust }`;
 *  what the device is now. Throws with the app's reason when it can't. */
export async function chooseDevice(choice) {
  const at = endpoint();
  if (!at) {
    if (choice.mode !== 'client') throw new Error("this device can't be a server");
    try {
      localStorage.setItem(PHONE_SERVER_KEY, choice.server);
      localStorage.setItem(PHONE_PROFILE_KEY, choice.profile || '');
    } catch { /* told: storage blocked, so this time only */ }
    return readDevice();
  }
  return call(at, 'PUT', choice);
}

/** Starts the device's server again, after it didn't: what the device is now
 *  (`local` while it runs, else the `problem`). */
export const startAgain = () => call(endpoint(), 'POST', null, '/start');

/** Moves the data another version made aside and starts with none, offered
 *  when `begins_again`: what the device is now, and where that data is, in
 *  `set_aside`. */
export const beginAgain = () => call(endpoint(), 'POST', null, '/begin-again');

/** What answers at `url` (a scheme and host): `palantarr`, `login` (it wants
 *  one before saying what it is), or why it's neither: `other`, `nothing`,
 *  `no-tls`, `timeout`, `unknown-name` or `certificate`, in `answer`; with
 *  the last, the certificate `shown` (`{ host, name, issuer, expires,
 *  sha256 }`), its own or its sign-in page's, where neither the device nor
 *  `trust` takes it. Asked by the app: a page can't read another origin's
 *  answer. A phone with no endpoint only knows whether anything is there. */
export async function probeServer(url, trust = {}) {
  const at = endpoint();
  if (!at) return { answer: (await reachable(url)) ? 'login' : 'nothing' };
  return call(at, 'POST', { server: url, trust }, '/probe');
}

/** Whether the app can be told to trust a server's own certificate. */
export const canTrust = () => !!endpoint();

/** The authority whose certificate a file's `bytes` hold: `{ name, issuer,
 *  expires, sha256, pem }`; throws why it's none. */
export const readAuthority = (bytes) => call(endpoint(), 'POST', { file: btoa(Array.from(bytes, (b) => String.fromCharCode(b)).join('')) }, '/authority');

/** Signs the app in to `server`, its certificates taken as `trust` says, for
 *  the copy of it kept here: asks how it goes every `every` ms, `show(login)` each time the user is still to
 *  approve it (`{ code, page, link }`: the code to enter on the page, or the
 *  link with it filled in). True once the server takes the app, or has no
 *  login; false if `show` says nobody's looking; throws why it failed, an
 *  error with `notOffered` where only the server's own page signs people in:
 *  trying again won't help, its page will. */
export async function signInTo(server, trust, show, every = 2000) {
  let { login } = await call(endpoint(), 'POST', { server, trust: trust || {} }, '/login');
  const at = login.server;
  while (login.step === 'waiting') {
    if (show(login) === false) return false;
    await new Promise((resolve) => { setTimeout(resolve, every); });
    ({ login } = await readDevice());
    if (login?.server !== at) throw new Error('signing in to another server took its place');
  }
  if (login.step === 'not_offered') throw Object.assign(new Error(`${new URL(at).host} signs people in on its own page alone`), { notOffered: true });
  if (login.step === 'failed') throw new Error(login.error);
  return true;
}

/** The page's API is the device's own server, when it's running. */
export function useLocal(device) {
  if (!device?.local) return;
  window.__PALANTARR_ENV__ = Object.assign(window.__PALANTARR_ENV__ || {}, { localServerUrl: device.local, instanceUrl: device.local });
}

async function call(at, method, body, path = '') {
  const headers = { [TOKEN_HEADER]: at.token };
  if (body) headers['content-type'] = 'application/json';
  const res = await fetch(`${at.url}/v1/device${path}`, { method, headers, body: body ? JSON.stringify(body) : undefined, cache: 'no-store' });
  const data = await res.json().catch(() => ({})); // told: a body that isn't JSON says its status below
  if (!res.ok) throw new Error(data.error || `the app answered ${res.status}`);
  return data;
}
