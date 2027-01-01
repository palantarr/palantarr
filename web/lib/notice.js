// A notice with something to press, laid over the page or in it: a dialog
// that blocks nothing, which lib/over.js makes a modal one while something is
// full screen, where a browser takes no press for anything else.

import { el } from './el.js';

/** `said` (what a screen reader says as `role`: `status`, `alert`) and the
 *  buttons `press`, with a Close last: it, or a device's own way back, does
 *  `close`. */
export function notice({ role, ...attrs }, said, press, close) {
  return el('dialog', {
    ...attrs,
    role: 'presentation',
    open: true,
    oncancel: (e) => { e.preventDefault(); close(); },
  }, [
    el('div', { class: 'notice-said', role }, said),
    ...press,
    // Where the keys go first: a key meant for what's full screen presses nothing else.
    el('button', { type: 'button', class: 'btn', autofocus: true, onclick: close }, 'Close'),
  ]);
}
