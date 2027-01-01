// The overlay hosting a contributed `ViewerOpen::Component` viewer (framed
// with short-lived asset grant access, or in-app when trusted): full, a
// floating miniplayer, or docked to the bottom bar. One overlay in three
// states by class: the viewer is never moved or remounted between them, so
// what it plays carries on. A viewer whose `input` is `captured` (a game)
// takes the pad and keys while it's full: it's closed by holding Esc, or a
// pad's Select and Start together (lib/spatial.js).

import { apiOrigin } from './api.js';
import { el, toast } from './dom.js';
import { framed, inApp, letGo, sessionFrame } from './frame.js';
import { canFloat, miniFit } from './miniplayer.js';
import { CAPTURES_INPUT, EXIT_EVENT, holdWatch } from './spatial.js';
import { syncNow } from './sync.js';

/** How far an arrow key moves or resizes the miniplayer, in pixels. */
const STEP = 20;

/** How a viewer that takes the input is closed, beside its Close button. */
const EXIT_CHORD = 'Hold Esc, or press Select and Start together on a gamepad';

let activeOverlay = null;

/** Takes `o` out of the page's keys, history and focus: no longer the open
 *  overlay. */
function detach(o, fromHistory) {
  if (activeOverlay === o) activeOverlay = null;
  document.removeEventListener('keydown', o.onKey);
  window.removeEventListener('popstate', o.onPopState);
  window.removeEventListener('resize', o.onResize);
  if (o.prevFocus && typeof o.prevFocus.focus === 'function') o.prevFocus.focus();
  if (!fromHistory && o.pushedHistory && history.state && history.state.palantarrViewer) {
    history.back();
  }
}

/** Closes the open viewer overlay, once its screen has finished (its saves,
 *  say: lib/frame.js letGo), and restores focus; then a device keeping a
 *  copy of its server syncs, sending what it wrote. A screen that couldn't
 *  finish holds it open, saying why itself. */
export async function closeViewerOverlay({ fromHistory = false } = {}) {
  const o = activeOverlay;
  if (!o || o.closing) return;
  o.closing = true;
  o.setClosing(true);
  const done = await letGo(o.content, o.plugin);
  o.closing = false;
  if (activeOverlay !== o) return;
  if (!done) {
    o.setClosing(false);
    // Back already took its entry: it's taken again, so Back closes it still.
    if (fromHistory) o.pushHistory();
    return;
  }
  detach(o, fromHistory);
  o.root.remove();
  sendWhatItWrote();
}

/** A device keeping a copy of its server sends what a closed viewer wrote
 *  at once, rather than at the next pass; one that couldn't is said. */
function sendWhatItWrote() {
  syncNow().then((notSynced) => { if (notSynced) toast(notSynced, true); });
}

/** Opens `viewer` for `item` in a full-viewport overlay, mounting its web
 *  component with `host` (in-app when `trusted`, unless it has threads, otherwise framed with
 *  `mediaOrigin` so `<video>`, `<audio>` and Range fetches can stream
 *  short-lived asset grant URLs), or palantarr's player for one that opens
 *  as a session. It can float as a miniplayer,
 *  moved by its head and resized from its corner (or by the arrow keys),
 *  kept where it was left in `place` (a user storage slot); or dock to the
 *  bottom bar. Esc (in its frame too: lib/frame.js passes it on) and the
 *  browser's Back close it only while it's full; one that takes the input
 *  is closed by its exit chord instead of Esc. `kept`: lib/frame.js framed. */
export function openViewerOverlay(viewer, item, host, { trusted = false, place = null, kept = null } = {}) {
  // Another open one gives way at once, finishing out of sight.
  const before = activeOverlay;
  if (before) {
    detach(before, false);
    before.root.hidden = true;
    letGo(before.content, before.plugin).then(() => { before.root.remove(); sendWhatItWrote(); });
  }
  const prevFocus = document.activeElement;
  const ui = { module: viewer.open.module, element: viewer.open.element };
  const title = `${item.title || item.id} — ${viewer.label || viewer.plugin}`;
  const captures = viewer.input === 'captured';
  const frameOptions = { title, focus: true, captures, kept };
  let content;
  if (viewer.open.kind === 'session') content = sessionFrame(viewer.plugin, host, frameOptions);
  else if (trusted && !viewer.threads) content = inApp(viewer.plugin, ui, host);
  else content = framed(viewer.plugin, ui, host, { ...frameOptions, mediaOrigin: apiOrigin(), threads: viewer.threads === true });

  let state = 'full';
  let rect = null;
  let ignorePop = false;
  const button = (label, aria, onclick) => el('button', { class: 'btn btn-xs', type: 'button', 'aria-label': aria, onclick }, label);
  const miniBtn = button('Miniplayer', 'Float viewer in a miniplayer', () => setState('mini'));
  const dockBtn = button('Dock', 'Dock viewer to bottom bar', () => setState('docked'));
  const expandBtn = button('Expand', 'Expand viewer', () => setState('full'));
  const closeBtn = button('Close (Esc)', 'Close viewer', () => closeViewerOverlay());
  const resizeBtn = el('button', {
    class: 'viewer-mini-resize',
    type: 'button',
    'aria-label': 'Resize miniplayer',
    title: 'Drag, or use the arrow keys, to resize',
  });
  const titleBox = el('button', {
    type: 'button',
    class: 'viewer-overlay-title',
    title: 'Drag, or use the arrow keys, to move',
    onclick: () => { if (state === 'docked') setState('full'); },
  }, [
    el('strong', {}, item.title || item.id),
    item.subtitle ? el('span', { class: 'muted text-xs' }, item.subtitle) : null,
    el('span', { class: 'muted text-xs' }, viewer.label || viewer.plugin),
  ]);
  const head = el('div', { class: 'viewer-overlay-head' }, [
    titleBox,
    el('div', { class: 'viewer-overlay-actions' }, [miniBtn, expandBtn, dockBtn, closeBtn]),
  ]);
  const body = el('div', { class: 'viewer-overlay-body' }, content);
  const root = el('div', { class: 'viewer-overlay', role: 'dialog', 'aria-modal': 'true', 'aria-label': title }, [
    head,
    body,
    resizeBtn,
  ]);
  body.addEventListener(EXIT_EVENT, () => closeViewerOverlay());

  const view = () => ({ w: window.innerWidth, h: window.innerHeight });

  /** Puts the miniplayer at `next` (brought within the window), keeping it
   *  for next time when `keep`. */
  const placeAt = (next, keep = false) => {
    rect = miniFit(next, view(), head.offsetHeight);
    for (const [k, v] of Object.entries({ x: rect.x, y: rect.y, w: rect.w, h: rect.h })) {
      root.style.setProperty(`--mini-${k}`, `${v}px`);
    }
    if (keep && place) place.setJson(rect);
  };

  const showButtons = () => {
    miniBtn.hidden = state === 'mini' || !canFloat(view());
    expandBtn.hidden = state === 'full';
    dockBtn.hidden = state === 'docked';
    const captured = captures && state === 'full';
    body.toggleAttribute(CAPTURES_INPUT, captured);
    closeBtn.textContent = state !== 'full' ? 'Close' : captured ? 'Close (hold Esc)' : 'Close (Esc)';
    closeBtn.title = captured ? EXIT_CHORD : '';
  };

  const pushViewerHistory = () => {
    try {
      history.pushState({ palantarrViewer: true }, '', location.href);
      if (activeOverlay) activeOverlay.pushedHistory = true;
    } catch (err) {
      // A sandboxed or restricted history: Back won't close it, Esc still does.
      console.error('Viewer overlay could not take a history entry', err);
    }
  };

  /** Full, mini or docked. Leaving full gives back its history entry, so
   *  Back goes on through the app; coming back to it takes one again. */
  const setState = (asked) => {
    const next = asked === 'mini' && !canFloat(view()) ? 'docked' : asked;
    const was = state;
    if (next === was) return;
    state = next;
    root.classList.toggle('mini', state === 'mini');
    root.classList.toggle('docked', state === 'docked');
    root.setAttribute('aria-modal', String(state === 'full'));
    titleBox.tabIndex = state === 'mini' ? 0 : -1;
    showButtons();
    if (state === 'mini') placeAt(rect || (place && place.getJson()));
    if (was === 'full' && activeOverlay && activeOverlay.pushedHistory && history.state && history.state.palantarrViewer) {
      activeOverlay.pushedHistory = false;
      ignorePop = true;
      history.back();
    } else if (state === 'full') {
      pushViewerHistory();
    }
  };

  /** `grip` moves or resizes the miniplayer by `change(rect, dx, dy)`: as
   *  the pointer that pressed it goes (held by it, the viewer's frame
   *  taking no pointer events meanwhile), and by the arrow keys on `keys`. */
  const handle = (grip, keys, change) => {
    grip.addEventListener('pointerdown', (e) => {
      const pressed = e.target.closest('button');
      if (state !== 'mini' || e.button !== 0 || (pressed && pressed !== grip && pressed !== keys)) return;
      e.preventDefault();
      const from = { ...rect };
      const [x0, y0] = [e.clientX, e.clientY];
      grip.setPointerCapture(e.pointerId);
      root.classList.add('moving');
      const move = (m) => placeAt(change(from, m.clientX - x0, m.clientY - y0));
      const end = () => {
        grip.removeEventListener('pointermove', move);
        grip.removeEventListener('pointerup', end);
        grip.removeEventListener('pointercancel', end);
        root.classList.remove('moving');
        placeAt(rect, true);
      };
      grip.addEventListener('pointermove', move);
      grip.addEventListener('pointerup', end);
      grip.addEventListener('pointercancel', end);
    });
    keys.addEventListener('keydown', (e) => {
      const by = { ArrowLeft: [-STEP, 0], ArrowRight: [STEP, 0], ArrowUp: [0, -STEP], ArrowDown: [0, STEP] }[e.key];
      if (state !== 'mini' || !by || e.target !== keys) return;
      e.preventDefault();
      placeAt(change(rect, by[0], by[1]), true);
    });
  };
  handle(head, titleBox, (r, dx, dy) => ({ ...r, x: r.x + dx, y: r.y + dy }));
  handle(resizeBtn, resizeBtn, (r, dx, dy) => ({ ...r, w: r.w + dx, h: r.h + dy }));

  const held = holdWatch('Escape');
  const onKey = (e) => {
    if (e.key !== 'Escape' || state !== 'full') return;
    if (!captures || held(e, performance.now())) closeViewerOverlay();
  };
  const onPopState = () => {
    if (ignorePop) { ignorePop = false; return; }
    if (state === 'full') closeViewerOverlay({ fromHistory: true });
  };
  // A window grown or shrunk keeps it inside; one too narrow docks it.
  const onResize = () => {
    showButtons();
    if (state !== 'mini') return;
    if (canFloat(view())) placeAt(rect);
    else setState('docked');
  };
  document.addEventListener('keydown', onKey);
  window.addEventListener('popstate', onPopState);
  window.addEventListener('resize', onResize);
  showButtons();
  document.body.appendChild(root);
  const setClosing = (closing) => {
    closeBtn.disabled = closing;
    if (closing) closeBtn.textContent = 'Closing…';
    else showButtons();
  };
  activeOverlay = {
    root, content, plugin: viewer.plugin, onKey, onPopState, onResize, prevFocus, pushedHistory: false,
    closing: false, setClosing, pushHistory: pushViewerHistory,
  };
  pushViewerHistory();
  return root;
}
