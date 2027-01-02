// The app's setup as steps: which follows which, what Back goes to, and
// where it was left, kept so closing the app midway loses nothing. Nothing
// secret is in it: signing in starts again.

import { trusts } from './certificate.js';

const KEY = 'palantarr.setup';

/** The step before each: Back's. One with none is where setup starts, or
 *  can't be undone. */
const BEFORE = {
  serve: 'welcome',
  address: 'welcome',
  scan: 'address',
  problem: 'address',
  certificate: 'address',
  authority: 'certificate',
  exactly: 'certificate',
  unchecked: 'certificate',
  server: 'address',
  'sign-in': 'server',
  'own-page': 'server',
  copy: 'server',
};

/** Steps that aren't taken up again by themselves: where to, instead. A
 *  server with no login for the app is asked again: it may have one by now. */
const RESUMED = { scan: () => 'address', 'own-page': () => 'sign-in', saving: (state) => (state.serve ? 'serve' : 'server') };

/** Setup's state: its `step`, and `address` (as typed), `server`,
 *  `profile`, `sure`, `plain`, `problem`, `host`, `copy`, `trust` and the
 *  certificate `shown` as they're answered. */
export const start = () => ({ step: 'welcome', address: '' });

/** The step Back goes to from `step`, or null. A device that can only
 *  connect starts at the address: there's nothing before it. A certificate
 *  refused is why it was come to. */
export function before(step, device, state = {}) {
  const to = step === 'certificate' && state.problem ? 'problem' : BEFORE[step] || null;
  return to === 'welcome' && !device.offers.includes('server') ? null : to;
}

/** The first step for `device`. */
export const first = (device) => (device.offers.includes('server') ? 'welcome' : 'address');

/** The step after the server's address is agreed to: signing in, for a copy
 *  this device can keep; else saving. */
export const afterServer = (device) => (device.offers.includes('keep_copy') ? 'sign-in' : 'saving');

/** Where setup was left, or null. */
export function left(storage = localStorage) {
  let state = null;
  try { state = JSON.parse(storage.getItem(KEY)); } catch { return null; } // told: storage blocked or not setup's: it starts over
  if (!state || typeof state.step !== 'string') return null;
  const step = RESUMED[state.step]?.(state) || state.step;
  const needsServer = ['server', 'sign-in', 'copy'].includes(step);
  return needsServer && !state.server ? { ...state, step: 'address' } : { ...state, step };
}

/** Keeps `state`; null forgets it. */
export function keep(state, storage = localStorage) {
  try {
    if (state) storage.setItem(KEY, JSON.stringify(state));
    else storage.removeItem(KEY);
  } catch { /* told: storage blocked: closing the app starts setup over */ }
}

/** What's saved for the answers in `state` (device.js's chooseDevice). */
export function choice(state) {
  if (state.serve) return { mode: 'server' };
  return { mode: 'client', server: state.server, keep_copy: !!state.copy, ...(state.profile ? { profile: state.profile } : {}), ...(trusts(state.trust) ? { trust: state.trust } : {}) };
}
