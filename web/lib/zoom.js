// The large controls' zoom (`:root.large`), where engines differ: whether
// viewport units are zoomed with the rest, and whether a frame is zoomed
// with its page. Measured, never told by an engine's name. All of it in one
// go, before anything is drawn.

/** A box of `css` in `doc`, seen by nobody, and what `measure` says of it. */
function measured(doc, tag, css, measure) {
  const node = doc.createElement(tag);
  Object.assign(node.style, { position: 'fixed', left: '0', top: '0', border: '0', visibility: 'hidden', ...css });
  doc.documentElement.append(node);
  try { return measure(node); } finally { node.remove(); }
}

const width = (doc, css) => measured(doc, 'div', css, (node) => node.offsetWidth);

/** `size` is nearer `whole` times `zoom` than `whole`: a scrollbar's width
 *  or a rounding apart is neither. */
const zoomedPast = (size, whole, zoom) => size > whole * (1 + zoom) / 2;

/** The zoom `page` is drawn at now. */
export const pageZoom = (page) => Number(page.defaultView.getComputedStyle(page.documentElement).getPropertyValue('--zoom')) || 1;

/** Whether `doc`, its root at `zoom`, zooms viewport units too, so 100vw is
 *  wider than its window: what they size is to be divided by it. */
export function unitsZoomed(doc, zoom) {
  if (zoom === 1) return true;
  return zoomedPast(width(doc, { width: '100vw' }), width(doc, { right: '0' }), zoom);
}

/** What a frame's root is given to be drawn at `page`'s `zoom`: nothing
 *  where a frame is zoomed with its page. */
export function frameZoom(page, zoom) {
  if (zoom === 1) return '';
  return measured(page, 'iframe', { width: '100px', height: '100px' }, (frame) => {
    const inside = frame.contentDocument;
    if (!zoomedPast(frame.contentWindow.innerWidth, frame.offsetWidth, zoom)) return '';
    inside.documentElement.style.zoom = String(zoom);
    return `--zoom:${zoom};--unit-zoom:${unitsZoomed(inside, zoom) ? zoom : 1};zoom:${zoom};`;
  });
}
