// Following a server: a device keeping a copy of one (the desktop app's own
// server, the page talking to it) keeps the user's documents in step with
// it. What the user is shown of it (`GET /api/v1/sync/status`), and a pass
// at once (`POST /api/v1/sync/now`) around a viewer: before it opens, the
// server's latest (a save, progress); once it's closed, what it wrote. A
// server following none says so once, and isn't asked again.

import { api } from './api.js';
import { ago } from './dom.js';
import { sameTitle } from './el.js';
import { hostOf } from './followed.js';

/** How long a viewer waits for a pass before it opens anyway. */
const BEFORE_OPENING_MS = 15000;

/** The status in a line, and its tone (a doctor dot's): '' for a server
 *  following none. */
export function syncLine(s) {
  if (!s || !s.following) return { tone: 'unknown', text: '' };
  const host = hostOf(s.following);
  const waiting = s.pending ? `${s.pending} change${s.pending === 1 ? '' : 's'} waiting to go` : 'nothing waiting';
  const last = s.last_synced ? `last in step ${ago(s.last_synced)}` : 'not yet in step';
  if (s.sign_in) return { tone: 'red', text: `Sign in to ${host} again. Nothing goes or comes until then; what's kept here stays. ${waiting}, ${last}.` };
  if (s.error) return { tone: 'red', text: `Can't keep in step with ${host}: ${s.error}. ${waiting}, ${last}.` };
  const refused = s.refused_places || [];
  const places = refused.length
    ? ` It didn't take where you got to in ${refused.length} item${refused.length === 1 ? '' : 's'} (${refused[0].error}): that stays here.` : '';
  const passed = (s.passed_places || []).length;
  const further = passed ? ` In ${passed} item${passed === 1 ? '' : 's'} you'd got further than the place reached last, which stands.` : '';
  const tone = s.last_synced ? 'green' : 'unknown';
  return { tone: places ? 'red' : tone, text: `Keeping a copy of ${host}: ${last}, ${waiting}.${places}${further}` };
}

/** What's said as item `of` (a library row) opens, if a place
 *  in it that was further on gave way to one reached later: null if none. */
function passedLine(s, of) {
  const gave = of && (s.passed_places || []).find((p) => sameTitle(of, { ...p.left, plugin: p.plugin }));
  if (!gave) return null;
  const { left, stands } = gave;
  const percent = (p) => (p.position != null ? `${Math.round(p.position * 100)}%` : '');
  const opens = percent(stands) ? `${percent(stands)}, the place reached last` : 'the place reached last';
  const was = left.finished ? 'finished it' : percent(left) ? `got to ${percent(left)}` : 'got elsewhere in it';
  return `It opens at ${opens}. You'd ${was} before, on this device or another.`;
}

let follows = null;

/** The server this page's server follows, whose copy it keeps (its address),
 *  or null: asked once a page. */
export function followedServer(status = api.syncStatus) {
  if (!follows) {
    follows = status().then((s) => (s && s.following) || null, (err) => {
      follows = null; // asked again next time
      console.error('Couldn\'t read whether this server keeps a copy of another', err);
      return null;
    });
  }
  return follows;
}

/** A pass now, if this page's server follows another, `say`ing it's under
 *  way; waits at most `ms`, then goes on (the pass carries on). Never
 *  stops what follows it: a pass that stopped short is the status's
 *  error, returned to be said, and logged. So is a place in the item `of`
 *  that gave way to one reached later (`passedLine`). */
export async function syncNow(say = () => {}, { status = api.syncStatus, now = api.syncNow, ms = BEFORE_OPENING_MS, of = null } = {}) {
  if (!(await followedServer(status))) return null;
  say('Syncing with your server…');
  let timer;
  const late = new Promise((resolve) => { timer = setTimeout(() => resolve({ late: true }), ms); });
  try {
    const s = await Promise.race([now(), late]);
    if (s.late) return 'Not synced yet: opening this device\'s copy, the rest syncs in the background';
    if (s.error) {
      console.warn('Sync stopped short', s.error);
      return syncLine(s).text;
    }
    return passedLine(s, of);
  } catch (err) {
    console.error('Sync failed', err);
    return `Couldn't sync: ${err.message}`;
  } finally {
    clearTimeout(timer);
  }
}

/** For tests: forget whether the server follows another. */
export function forgetFollowing() {
  follows = null;
}
