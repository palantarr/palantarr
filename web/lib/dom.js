// Tiny DOM + formatting helpers. Keeps app.js declarative without pulling in a
// framework - the whole point of the plain-HTML approach.

import { el } from './el.js';
import { reading } from './failures.js';
import { notice } from './notice.js';

export {
  copyText, el, bytes, unanswered, provenance, fieldText, imageSrc, picture, itemRow, typeColour, localDay, svgEl, permissionLabel, installLabel, failed, HOST_HELPERS,
  suggest, termText,
} from './el.js';

/** Replace all children of a node. */
export function clear(node) {
  node.replaceChildren();
  return node;
}

/** `line`'s contents replaced by `children`. Focus on a control in it goes
 *  to the new one there, or waits on the line until there is one. */
export function refill(line, ...children) {
  const held = line.contains(document.activeElement);
  line.replaceChildren(...children);
  if (!held) return;
  line.tabIndex = -1;
  (line.querySelector('button') || line).focus();
}

/** Relative "time ago" from an ISO string, e.g. "3d ago". '' for null. */
export function ago(iso) {
  if (!iso) return '';
  const then = new Date(iso).getTime();
  if (Number.isNaN(then)) return '';
  const secs = Math.max(0, (Date.now() - then) / 1000);
  const units = [
    ['y', 31536000], ['mo', 2592000], ['d', 86400],
    ['h', 3600], ['m', 60], ['s', 1],
  ];
  for (const [label, size] of units) {
    if (secs >= size) return `${Math.floor(secs / size)}${label} ago`;
  }
  return 'just now';
}

let toastTimer = null;
/** Says `message` over the page: for a moment, or when `isError`, in red
 *  until it's closed or something else is said. */
export function toast(message, isError = false) {
  const shown = document.getElementById('toast');
  if (!shown) return;
  clearTimeout(toastTimer);
  const quiet = () => el('div', { id: 'toast', class: 'toast', hidden: true });
  if (isError) {
    const bar = notice({ id: 'toast', class: 'toast err', role: 'alert' }, String(message), [], () => bar.replaceWith(quiet()));
    shown.replaceWith(bar);
    return;
  }
  const node = quiet();
  node.textContent = message;
  node.hidden = false;
  shown.replaceWith(node);
  toastTimer = setTimeout(() => { node.hidden = true; }, 3200);
}

/** One of the shell's background reads (lib/failures.js's reading): its
 *  value, or its fallback when it failed, logged and toasted. */
export const readOr = reading(toast);
