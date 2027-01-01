// A modal dialog over the page: one of a kind at a time, closed by Escape,
// its ✕, or a click beside it, with the keyboard kept inside it.

import { el } from './dom.js';

const FOCUSABLE = 'a[href], button:not([disabled]), input:not([disabled]):not([type="hidden"]), select:not([disabled]), textarea:not([disabled]), iframe, [tabindex]:not([tabindex="-1"])';

/** The close of each kind's dialog that's open. */
const open = new Map();

/** `box` shown as a modal dialog of `kind`, named by its first heading.
 *  Opening another of the same kind closes this one first. Escape, a click
 *  beside it, or the returned `close` closes it; Tab and Shift+Tab stay
 *  inside it, and focus goes back to where it was; `onClose`, if given,
 *  is told once it has closed, however it was. */
export function openModal(kind, box, onClose) {
  const previous = open.get(kind);
  if (previous) previous();
  const before = document.activeElement;
  const overlay = el('dialog', { class: 'dc-overlay', role: 'presentation', open: true }, box);
  box.setAttribute('role', 'dialog');
  box.setAttribute('aria-modal', 'true');
  box.tabIndex = -1;
  const heading = box.querySelector('h1, h2, h3');
  if (heading) {
    if (!heading.id) heading.id = `dialog-${kind.replace(/\W+/g, '-')}`;
    box.setAttribute('aria-labelledby', heading.id);
  }
  const onKey = (e) => {
    if (overlay !== topmost()) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      close();
    } else if (e.key === 'Tab') keepInside(e, box);
  };
  function close() {
    if (open.get(kind) !== close) return;
    open.delete(kind);
    document.removeEventListener('keydown', onKey, true);
    overlay.remove();
    if (before && before.isConnected && typeof before.focus === 'function') before.focus();
    if (onClose) onClose();
  }
  overlay.addEventListener('click', (e) => { if (e.target === overlay) close(); });
  document.addEventListener('keydown', onKey, true);
  open.set(kind, close);
  document.body.appendChild(overlay);
  (box.querySelector('[autofocus]') || box).focus();
  return close;
}

/** The dialog on top, the last opened. */
function topmost() {
  const all = document.querySelectorAll('.dc-overlay');
  return all[all.length - 1] || null;
}

/** Tab past the last of `box`'s controls goes to its first, Shift+Tab
 *  before its first to its last. */
function keepInside(e, box) {
  const items = [...box.querySelectorAll(FOCUSABLE)].filter((n) => n.getClientRects().length);
  if (!items.length) { e.preventDefault(); return; }
  const first = items[0];
  const last = items[items.length - 1];
  const at = document.activeElement;
  const outside = at === box || !box.contains(at);
  if (e.shiftKey && (at === first || outside)) {
    e.preventDefault();
    last.focus();
  } else if (!e.shiftKey && (at === last || outside)) {
    e.preventDefault();
    first.focus();
  }
}
