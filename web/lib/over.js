// What the app lays over a viewer (a toast, a dialog, the palette) over
// whatever is full screen too, where the browser shows that alone: each is
// raised as a popover, which it draws above. Any kind of notice, a new one
// too, that's in the body and laid over a viewer (web/tests/layers.test.mjs).
// A browser takes no press or key for one: what has something to press is a
// `<dialog>` (lib/modal.js, lib/notice.js), raised as a modal one, for which it does.

/** The layer a viewer is on: what's over it is on a higher one. */
export const VIEWER_LAYER = 95;

const layer = (node) => Number(getComputedStyle(node).zIndex) || 0;

function laidOver(node) {
  const { display, position } = getComputedStyle(node);
  return display !== 'none' && position === 'fixed' && layer(node) > VIEWER_LAYER;
}

/** Whether `node` can be raised, and what's in it pressed then. */
const raisable = (node) => !!node.showPopover
  && (node.localName === 'dialog' || !node.querySelector('button, a[href], input, select, textarea'));

/** `change` made to `node`, the focus in it staying where it was. */
function holding(node, change) {
  const at = node.ownerDocument.activeElement;
  change();
  if (node.contains(at)) at.focus();
}

function raise(node) {
  if (node.localName === 'dialog') {
    holding(node, () => { node.open = false; node.showModal(); });
    return;
  }
  node.setAttribute('popover', 'manual');
  node.showPopover();
}

function lower(node) {
  if (node.localName === 'dialog') {
    if (node.isConnected) holding(node, () => { node.close(); node.open = true; });
  } else node.removeAttribute('popover');
}

/** Keeps what `doc`'s body lays over a viewer over what's full screen. */
export function keepOver(doc = document) {
  let raised = [];

  /** Raises what's shown, each over those on lower layers. */
  function draw() {
    const full = doc.fullscreenElement;
    const children = [...doc.body.children];
    for (const node of children) watching.observe(node, { attributes: true, attributeFilter: ['hidden'] });
    const over = full.contains(doc.body) ? []
      : children.filter((n) => !n.contains(full) && laidOver(n)).sort((a, b) => layer(a) - layer(b));
    if (!over.every(raisable)) {
      console.warn('What the app says can\'t be shown and pressed over full screen here: left, so that it can', over);
      doc.exitFullscreen();
      return;
    }
    const changed = over.findIndex((n, i) => raised[i] !== n);
    const from = changed < 0 ? over.length : changed;
    raised.slice(from).forEach(lower);
    over.slice(from).forEach(raise);
    raised = over;
  }

  const watching = new MutationObserver(draw);
  doc.addEventListener('fullscreenchange', () => {
    raised.forEach(lower);
    raised = [];
    watching.disconnect();
    if (!doc.fullscreenElement) return;
    watching.observe(doc.body, { childList: true });
    draw();
  });
}
