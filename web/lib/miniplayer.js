// Where a viewer floating as a miniplayer sits: a rectangle `{ x, y, w, h }`
// in the window's pixels, its head included. A corner by default, always
// within the window, never smaller than usable; none on a narrow screen.

/** Its distance from the window's edges. */
export const MINI_MARGIN = 16;

/** The smallest it's resized to. */
export const MINI_MIN = { w: 280, h: 180 };

/** Its width by default (its body 16:9 below its head). */
const MINI_WIDTH = 480;

/** Below this window width there's no room to float in: it docks instead. */
const NARROW = 640;

const clamp = (n, lo, hi) => Math.min(Math.max(n, lo), Math.max(lo, hi));

/** Whether a window of `view` (`{ w, h }`) has room for a miniplayer. */
export function canFloat(view) {
  return view.w >= NARROW;
}

/** Its place by default in `view`, with a head `head` pixels high: the
 *  bottom-right corner. */
export function miniDefault(view, head = 0) {
  const w = Math.min(MINI_WIDTH, view.w - 2 * MINI_MARGIN);
  const h = Math.round((w * 9) / 16) + head;
  return { x: view.w - w - MINI_MARGIN, y: view.h - h - MINI_MARGIN, w, h };
}

/** `place` brought within `view`: no smaller than usable, no bigger than
 *  the window, and wholly inside it. Anything that isn't a place is the
 *  default. */
export function miniFit(place, view, head = 0) {
  const ok = place && ['x', 'y', 'w', 'h'].every((k) => Number.isFinite(place[k]));
  if (!ok) return miniDefault(view, head);
  const w = clamp(Math.round(place.w), MINI_MIN.w, view.w - 2 * MINI_MARGIN);
  const h = clamp(Math.round(place.h), MINI_MIN.h, view.h - 2 * MINI_MARGIN);
  return {
    x: clamp(Math.round(place.x), MINI_MARGIN, view.w - w - MINI_MARGIN),
    y: clamp(Math.round(place.y), MINI_MARGIN, view.h - h - MINI_MARGIN),
    w,
    h,
  };
}
