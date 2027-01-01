// Requests the server hasn't answered. One neither fails nor logs while it
// waits, so a screen would say "Loading…" for as long as that takes, and
// nothing of why: past ten seconds each is logged by name, and the app says it's
// waiting (`showWaiting`), over whatever is open.

import { el, watcher } from './el.js';
import { notice } from './notice.js';

const seconds = (ms) => `${Math.round(ms / 1000)} s`;

/** What's said of `slow` at `now`: nothing for none. */
export function waitingLine(slow, now) {
  if (!slow.length) return '';
  const longest = seconds(now - Math.min(...slow.map((s) => s.since)));
  return slow.length === 1
    ? `The server hasn't answered for ${longest}. Still waiting…`
    : `The server hasn't answered ${slow.length} requests, the longest for ${longest}. Still waiting…`;
}

const requests = watcher();

/** Watches one of the app's requests: `watcher`'s `watch`. */
export const watched = requests.watch;

/** Says in the page, above every screen, how long the server has been
 *  waited for, with a Reload, while it is, or until it's closed: it's back
 *  when, all of them answered, one is waited for again. */
export function showWaiting() {
  const text = el('span', {});
  let closed = false;
  const bar = notice({ class: 'waiting-bar', role: 'status', hidden: true }, [text], [
    el('button', { class: 'btn', type: 'button', onclick: () => location.reload() }, 'Reload'),
  ], () => { closed = true; bar.hidden = true; });
  document.body.append(bar);
  let slow = [];
  let tick = null;
  const draw = () => { text.textContent = waitingLine(slow, Date.now()); };
  requests.onChange((next) => {
    slow = next;
    closed &&= slow.length > 0;
    bar.hidden = closed || !slow.length;
    draw();
    clearInterval(tick);
    tick = slow.length ? setInterval(draw, 1000) : null;
  });
}
