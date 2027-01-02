// The address large media comes by, when the server has one of its own for
// it (crates/server/src/media_address.rs). A browser goes by what its device
// trusts, and can't be told otherwise, nor say why it couldn't get through:
// so the address is tried once before anything is opened from it, and one
// that can't be reached is said in words, or the app's own used instead, as
// the server's rule has it.

import { api, apiOrigin, itemDownload } from './api.js';

/** Answers with nothing, to whoever tries it. */
const TRY = '/api/v1/asset-grants/-';
/** How long what's found out is taken for so. */
const HOLDS_MS = 60_000;
/** How long the address has to answer. */
const WAIT_MS = 8000;
/** How long after a first failure it's tried again. */
const AGAIN_MS = 400;

const http = (url) => url.replace(/^ws/, 'http');
const known = new Map();

/** `find()`'s answer, asked once a while; a failure is asked again. */
function held(key, find) {
  const last = known.get(key);
  if (last && performance.now() - last.at < HOLDS_MS) return last.found;
  const found = find();
  known.set(key, { at: performance.now(), found });
  found.catch(() => known.delete(key)); // told: by who asked
  return found;
}

/** Forgets what was found out: the rule was changed, say. */
export const forgetMediaAddress = () => known.clear();

/** { address, out_of_reach, … }: the server's rule. */
export const mediaRule = () => held('rule', () => api.mediaAddress());

const ask = (origin) => fetch(http(origin) + TRY, { credentials: 'omit', cache: 'no-store', referrerPolicy: 'no-referrer', signal: AbortSignal.timeout(WAIT_MS) });

/** What `origin` answers, tried once more if it fails at once: an app around
 *  the page may be asked of a certificate only as it's refused. */
async function answerOf(origin) {
  try { return await ask(origin); } catch (e) {
    if (!(e instanceof TypeError)) throw e;
    console.warn(`The media address ${origin} failed at first, and is tried again:`, e);
    await new Promise((resolve) => { setTimeout(resolve, AGAIN_MS); });
    return ask(origin);
  }
}

/** Resolves once the media address `origin` has answered; throws why not. */
function tried(origin) {
  return held(origin, async () => {
    let answer;
    try {
      answer = await answerOf(origin);
    } catch (e) {
      console.error(`The media address ${origin} couldn't be reached:`, e);
      throw outOfReach(origin, 'This device can\'t get to it, or doesn\'t trust its certificate');
    }
    if (answer.status !== 204) throw outOfReach(origin, `Something else answers there (HTTP ${answer.status})`);
  });
}

const outOfReach = (origin, why) => new Error(`Media comes from ${http(origin)}, which can't be reached. ${why}.`);

/** `granted`, its `url` whole against `origin` and reached from here; else
 *  what `again()` (asked by the app's address) grants, if the rule lets it. */
export async function usable(granted, again, origin = apiOrigin()) {
  const whole = (got) => ({ ...got, url: new URL(got.url, origin).href });
  const given = whole(granted);
  const at = new URL(given.url).origin;
  if (at === new URL(origin).origin) return given;
  try {
    await tried(at);
    return given;
  } catch (e) {
    if ((await mediaRule()).out_of_reach !== 'app') throw e;
    console.warn(`${e.message} The app's own address is used instead.`);
    return whole(await again());
  }
}

/** Where `url`, a download the app's address gives, is fetched from now. */
export async function downloadFrom(url) {
  if (!(await mediaRule()).address) return url;
  const there = await usable(await itemDownload.grant(url), async () => ({ url: itemDownload.byApp(url) }));
  return there.url;
}
