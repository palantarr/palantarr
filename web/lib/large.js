// Large controls on this device: on or off as its user chose; not chosen, a
// frontend's own (a TV's). Offered once, when a pad is first used.

import { browserStore } from './api.js';
import { el } from './el.js';
import { pageZoom, unitsZoomed } from './zoom.js';

const KEY = 'palantarr.large';
const ASKED = 'palantarr.large.asked';

const read = (key) => { try { return browserStore().getItem(key); } catch { return null; } }; // told: storage blocked, so not chosen
const write = (key, value) => { try { browserStore().setItem(key, value); } catch { /* told: storage blocked, so this time only */ } };

/** `on`, `off`, or null while its user hasn't chosen. */
export function largeChoice() {
  const kept = read(KEY);
  return kept === 'on' || kept === 'off' ? kept : null;
}

/** Whether controls are large: the user's choice, else `suggested`. */
export const isLarge = (suggested) => (largeChoice() ? largeChoice() === 'on' : !!suggested);

let suggestedNow = false;

/** Draws the page's controls large or not: `suggested` is what the screen
 *  shown asks for. Viewport units are measured at that zoom here, before
 *  anything is drawn at it. */
export function applyLarge(suggested = suggestedNow) {
  suggestedNow = !!suggested;
  const { classList } = document.documentElement;
  const large = isLarge(suggested);
  classList.toggle('large', large);
  if (large) classList.toggle('units-fit', !unitsZoomed(document, pageZoom(document)));
}

/** Calls `changed` when large controls take their other zoom, a window
 *  becoming a phone's width or no longer (linear.css). */
export function onZoomChange(changed) {
  matchMedia('(max-width: 600px)').addEventListener('change', changed);
}

/** The user's choice, kept and applied at once. */
export function chooseLarge(on) {
  write(KEY, on ? 'on' : 'off');
  applyLarge();
}

/** Takes the choice made in the app's setup for a server's own page, once:
 *  `?large=on` in the address, dropped from it. */
export function largeFromAddress() {
  const at = new URL(location.href);
  const said = at.searchParams.get('large');
  if (said === null) return;
  if ((said === 'on' || said === 'off') && !largeChoice()) write(KEY, said);
  at.searchParams.delete('large');
  history.replaceState(null, '', at);
}

/** A pad is in use: offers large controls, unless they are already, or it
 *  was answered before. */
export function offerLarge() {
  if (largeChoice() || document.documentElement.classList.contains('large') || read(ASKED)) return;
  if (document.getElementById('large-offer')) return;
  const answer = (on) => { write(ASKED, '1'); chooseLarge(on); bar.remove(); };
  const bar = el('div', { id: 'large-offer', class: 'large-offer', role: 'status' }, [
    el('span', {}, 'Using a controller? Everything can be larger. '),
    el('button', { type: 'button', class: 'btn btn-primary', onclick: () => answer(true) }, 'Make it larger'),
    el('button', { type: 'button', class: 'btn', onclick: () => answer(false) }, 'No, thanks'),
  ]);
  document.body.appendChild(bar);
}
