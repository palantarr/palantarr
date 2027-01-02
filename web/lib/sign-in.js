// Signing the app in to a server behind a login, for the copy of it kept
// here: the code and the page to enter it on, shown until it's approved.

import { openExternal } from './api.js';
import { signInTo } from './device.js';
import { el, refill } from './dom.js';

/** Signs in to `server`, its certificates taken as `trust` says, each step said in `line` (a server-status line);
 *  as signInTo: true once done, false once `line` is gone, or throws. */
export function signIn(server, trust, line) {
  const say = (...what) => refill(line, el('span', { class: 'doctor-dot unknown' }), ...what);
  let shown = null;
  say(el('span', {}, `Asking ${server} whether it has a login…`));
  return signInTo(server, trust, ({ code, page, link }) => {
    if (!line.isConnected) return false;
    if (shown !== code) {
      shown = code;
      say(
        el('span', {}, ['Open ', el('b', {}, page), ' in any browser and enter the code ', el('b', {}, code), '. Waiting for you to approve it…']),
        el('button', { class: 'btn btn-xs', type: 'button', onclick: () => openExternal(link) }, 'Open the page'),
      );
    }
    return true;
  });
}
