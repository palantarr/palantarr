// A link the app's window was to open in this device's browser, and nothing
// here did (desktop/src/browser.rs says so, as an event on the page): said
// in the page beside what was pressed, with its address to open elsewhere,
// so it's gone when that is and covers nothing.

import { webLink } from './api.js';
import { el } from './el.js';
import { notice } from './notice.js';

/** The event, its detail the address. */
export const NOT_OPENED = 'palantarr:not-opened';

/** Puts `bar` where the link was: under it in a sign-in's own line, else at
 *  the end of the dialog it's in, or the top of the page; over what's full
 *  screen, where none of those is seen. */
function place(bar) {
  if (document.fullscreenElement) {
    bar.classList.add('not-opened-over');
    document.body.append(bar);
    return;
  }
  const pressed = document.activeElement;
  if (pressed?.closest('.setup-line, .server-status') && pressed.matches('button, a')) pressed.after(bar);
  else {
    const dialog = pressed?.closest('[aria-modal="true"]');
    if (dialog) dialog.append(bar);
    else document.querySelector('main').prepend(bar);
  }
  bar.scrollIntoView({ block: 'nearest' });
}

function show(url) {
  document.getElementById('not-opened')?.remove();
  const bar = notice({ id: 'not-opened', class: 'not-opened', role: 'alert' }, [
    el('span', {}, 'Nothing on this device opened the page. Open it in a browser:'),
    el('span', { class: 'invite-link' }, url),
  ], [], () => bar.remove());
  place(bar);
}

/** Watches `page` for links not opened, each shown by `say`. */
export function watchNotOpened(page = window, say = show) {
  page.addEventListener(NOT_OPENED, (e) => { if (webLink(e.detail)) say(e.detail); });
}
