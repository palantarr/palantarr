// Keyboard, remote and gamepad navigation (principle 4: the same UI). An
// arrow moves focus to the nearest control that way; Escape, Backspace and
// a remote's Back go back a route when nothing is open to close; a pad's
// d-pad and A/B are the arrows, Enter and Escape. Anything that handles a
// key itself (a text field, a list, a dialog) keeps it. A plugin's frame
// runs the same (frame.html, sent this file's text): an arrow with nowhere
// to go in the frame leaves it, and one into a frame carries on inside.
// What takes the input (a game) is marked `data-captures-input`: while it's
// in the page a pad presses no keys, but for its exit chord, Select and
// Start together, which it is sent as `palantarr:exit`; keys pressed inside
// it are its own.

/** A pad's buttons (the Gamepad API's standard mapping) and their keys. */
const PAD_KEYS = [[0, 'Enter'], [1, 'Escape'], [12, 'ArrowUp'], [13, 'ArrowDown'], [14, 'ArrowLeft'], [15, 'ArrowRight']];

/** A pad's Select and Start (the standard mapping): together, the way out of
 *  what takes the input. */
const EXIT_CHORD = [8, 9];

/** How long a key is held before it counts as held, in milliseconds. */
export const HOLD_MS = 1000;

/** The mark on what takes the pad and keys while it's in the page. */
export const CAPTURES_INPUT = 'data-captures-input';

/** What the pad's exit chord sends to what takes the input. */
export const EXIT_EVENT = 'palantarr:exit';

const ARROWS = { ArrowUp: 'up', ArrowDown: 'down', ArrowLeft: 'left', ArrowRight: 'right' };

/** The directions focus moves in. */
export const DIRECTIONS = new Set(Object.values(ARROWS));

/** What counts as a control. */
const CONTROLS = 'a[href], button:not([disabled]), input:not([disabled]):not([type="hidden"]), select:not([disabled]),'
  + ' textarea:not([disabled]), summary, iframe, [tabindex]:not([tabindex="-1"])';

/** What's open that Escape closes rather than going back. */
const OPEN = '[aria-modal="true"], .palette-overlay, .dc-overlay, #app-menu';

/** Inputs typed into on one line: left and right are their own. */
const LINE_TYPES = new Set(['text', 'search', 'email', 'url', 'tel', 'password', '']);

/** Inputs whose arrows are all their own. */
const ARROW_TYPES = new Set(['number', 'date', 'datetime-local', 'month', 'time', 'week', 'color']);

/** How much being off to the side counts against a control, beside its distance. */
const SIDEWAYS = 2;

/** The gap from `lo..hi` to `a..b` (0 where they overlap). */
const gap = (lo, hi, a, b) => Math.max(0, a - hi, lo - b);

/** The control among `boxes` (`{ x, y, w, h }`) nearest to `from` in `dir`
 *  (`up`, `down`, `left`, `right`), or null: one wholly that way, scored by
 *  its distance and, more heavily, how far off to the side it is. */
export function nearestTo(from, boxes, dir) {
  const across = dir === 'left' || dir === 'right';
  let best = null;
  let bestScore = Infinity;
  for (const b of boxes) {
    if (b === from || b.w <= 0 || b.h <= 0) continue;
    const ahead = {
      right: b.x - (from.x + from.w),
      left: from.x - (b.x + b.w),
      down: b.y - (from.y + from.h),
      up: from.y - (b.y + b.h),
    }[dir];
    if (ahead < -1) continue;
    const side = across ? gap(from.y, from.y + from.h, b.y, b.y + b.h) : gap(from.x, from.x + from.w, b.x, b.x + b.w);
    const score = Math.max(0, ahead) + SIDEWAYS * side;
    if (score < bestScore) { best = b; bestScore = score; }
  }
  return best;
}

/** The control among `boxes` closest to `was`, any way, or null: where a
 *  focused control removed from the page is drawn again. */
export function closestTo(was, boxes) {
  let best = null;
  let bestGap = Infinity;
  for (const b of boxes) {
    if (b.w <= 0 || b.h <= 0) continue;
    const g = gap(was.x, was.x + was.w, b.x, b.x + b.w) + gap(was.y, was.y + was.h, b.y, b.y + b.h);
    if (g < bestGap) { best = b; bestGap = g; }
  }
  return best;
}

/** The edge of a `view` (`{ w, h }`) that focus moving `dir` comes in by,
 *  as a box to move from. */
export function edgeOf(view, dir) {
  return {
    down: { x: 0, y: 0, w: view.w, h: 0 },
    up: { x: 0, y: view.h, w: view.w, h: 0 },
    right: { x: 0, y: 0, w: 0, h: view.h },
    left: { x: view.w, y: 0, w: 0, h: view.h },
  }[dir];
}

/** Whether a key (`{ key, alt, ctrl, meta, editing }`) means Back. */
export function isBackKey({ key, alt, ctrl, meta, editing }) {
  if (alt || ctrl || meta) return false;
  if (key === 'BrowserBack' || key === 'GoBack') return true;
  return (key === 'Escape' || key === 'Backspace') && !editing;
}

/** The keys a pad's buttons press, from its `before` and `now` pressed
 *  states (arrays of booleans): each once, as it goes down. */
export function padPresses(before, now) {
  if (!before) return [];
  return PAD_KEYS.filter(([i]) => now[i] && !before[i]).map(([, key]) => key);
}

/** Whether a pad's exit chord (Select and Start) went down, from its
 *  `before` and `now` pressed states: once, as the second of them does. */
export function padChord(before, now) {
  if (!before) return false;
  return EXIT_CHORD.every((i) => now[i]) && !EXIT_CHORD.every((i) => before[i]);
}

/** What a pad's change from `before` to `now` does: the `keys` it presses
 *  and whether it `exit`s. While the input is `captured`, it presses none:
 *  every button is the capturer's, but for the exit chord. */
export function padActions(before, now, captured) {
  return captured ? { keys: [], exit: padChord(before, now) } : { keys: padPresses(before, now), exit: false };
}

/** Watches for `key` held down `ms` long, seen by its repeats (a key's
 *  release isn't seen where it's passed on from a frame): a function of a
 *  keydown (`{ key, repeat }`) and its time, true once it has been. */
export function holdWatch(key, ms = HOLD_MS) {
  let since = null;
  return (e, now) => {
    if (e.key !== key) return false;
    if (!e.repeat || since === null) { since = now; return false; }
    if (now - since < ms) return false;
    since = null;
    return true;
  };
}

/** Whether a control (`{ tag, type, editable, list }`) keeps the arrow
 *  `dir` for itself: a one-line field or a slider left and right; a text
 *  area, an open list (`list`: several rows shown) or a picker all four.
 *  A closed list keeps none, so passing it never changes it (Enter opens
 *  it). */
export function keepsArrow({ tag, type = '', editable = false, list = false }, dir) {
  if (editable || tag === 'TEXTAREA') return true;
  if (tag === 'SELECT') return list;
  if (tag !== 'INPUT') return false;
  const t = type.toLowerCase();
  const sideways = dir === 'left' || dir === 'right';
  return ARROW_TYPES.has(t) || ((LINE_TYPES.has(t) || t === 'range') && sideways);
}

const shapeOf = (node) => ({
  tag: node.tagName,
  type: node.getAttribute?.('type') || '',
  editable: !!node.isContentEditable,
  list: node.tagName === 'SELECT' && (node.multiple || node.size > 1),
});

/** Whether `node` takes typing (Escape and Backspace are its own). */
function editing(node) {
  if (!node || node.nodeType !== 1) return false;
  const shape = shapeOf(node);
  return keepsArrow(shape, 'left') && shape.type.toLowerCase() !== 'range';
}

/** The controls in `root`, those in open shadow roots within it included. */
function within(root) {
  const found = [...root.querySelectorAll(CONTROLS)];
  for (const n of root.querySelectorAll('*')) if (n.shadowRoot) found.push(...within(n.shadowRoot));
  return found;
}

/** The controls that can take focus now: within an open dialog if there is
 *  one, and on screen. */
function controls(doc) {
  const dialogs = doc.querySelectorAll('[aria-modal="true"]');
  const scope = dialogs.length ? dialogs[dialogs.length - 1] : doc;
  return within(scope).filter((n) => !n.closest('[inert], [hidden]'));
}

/** The focused control in `doc`, inside a shadow root if it's in one. */
function focused(doc) {
  let a = doc.activeElement;
  while (a?.shadowRoot?.activeElement) a = a.shadowRoot.activeElement;
  return a;
}

/** What a key or focus event happened on, inside a shadow root if it was. */
const origin = (e) => e.composedPath?.()[0] || e.target;

const boxOf = (n) => {
  const r = n.getBoundingClientRect();
  return { node: n, x: r.left, y: r.top, w: r.width, h: r.height };
};

/** The way focus last went into each frame. */
const wentIn = new WeakMap();

/** The direction focus went into `iframe` by, if it's still on it: a frame
 *  that was loading then heard nothing of it, and is told once it has. */
export const wentInto = (iframe) => (iframe.ownerDocument.activeElement === iframe ? wentIn.get(iframe) : null) || null;

/** Moves focus in `dir` from `from` (a box; by default the focused
 *  control's, or with none the first control). Focus moved into a frame
 *  carries on inside it. */
function move(doc, dir, from = null) {
  const boxes = controls(doc).map(boxOf);
  const active = doc.activeElement && doc.activeElement !== doc.body ? focused(doc) : null;
  const at = from || (active && boxes.find((b) => b.node === active));
  const next = at ? nearestTo(at, boxes, dir) : boxes.find((b) => b.w > 0 && b.h > 0);
  if (!next) return false;
  next.node.focus();
  next.node.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
  if (next.node.tagName === 'IFRAME') {
    wentIn.set(next.node, dir);
    next.node.contentWindow?.postMessage({ palantarrFocus: dir }, '*');
  }
  return true;
}

/** Presses `key` on the focused control, as a keyboard would; Enter on a
 *  control that isn't a text field is a click (a synthetic Enter
 *  activates nothing). On a frame, it's pressed inside it. */
function press(doc, key) {
  const target = focused(doc) || doc.body;
  if (target.tagName === 'IFRAME') { target.contentWindow?.postMessage({ palantarrKey: key }, '*'); return; }
  if (key === 'Enter' && target !== doc.body && !editing(target)) { target.click(); return; }
  target.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
}

/** Keeps the focus in `doc` when a screen draws again: a focused control
 *  removed from the page passes it to the control closest to where it was,
 *  rather than dropping it to the page. */
function keepFocus(doc) {
  let last = null;
  doc.addEventListener('focusin', (e) => { if (e.target !== doc.body) last = boxOf(origin(e)); });
  new doc.defaultView.MutationObserver(() => {
    if (!last || last.node.isConnected || !doc.hasFocus() || (doc.activeElement && doc.activeElement !== doc.body)) return;
    const next = closestTo(last, controls(doc).map(boxOf));
    last = null;
    next?.node.focus();
  }).observe(doc.body, { childList: true, subtree: true });
}

/** Arrow keys in `e`, unmodified and not typing: their direction. */
function arrowOf(e) {
  const dir = ARROWS[e.key];
  if (!dir || e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return null;
  const at = origin(e);
  return at?.nodeType === 1 && keepsArrow(shapeOf(at), dir) ? null : dir;
}

/** Moves focus in the shell from `iframe` in `dir`: an arrow that had
 *  nowhere to go inside it. */
export function leaveFrame(iframe, dir) {
  move(iframe.ownerDocument, dir, boxOf(iframe));
}

/** Navigation inside a plugin's frame (`win`), telling the shell by
 *  `send`: `{ edge: dir }` for an arrow with nowhere to go in the frame,
 *  `{ key }` for Back (Escape is passed on by frame.html itself). The
 *  shell's `{ palantarrFocus: dir }` brings focus in by that edge, or on
 *  through the frame when it has nothing to focus, and
 *  `{ palantarrKey: key }` presses a pad's key here. `into`: a direction
 *  focus came in by before this started. `captured`: the screen takes the
 *  input, so the keys pressed in it are all its own. */
export function startFrameNav(win, send, into = null, { captured = false } = {}) {
  const doc = win.document;
  const step = (dir) => { if (!move(doc, dir)) send({ edge: dir }); };
  const enter = (dir) => move(doc, dir, edgeOf({ w: win.innerWidth, h: win.innerHeight }, dir));
  // Come in before the screen has drawn a control: it's focused once one
  // is, if focus is still on the frame (not passed on, nothing pressed).
  let pending = null;
  const watch = new win.MutationObserver(() => {
    if (!pending) return;
    if (!doc.hasFocus() || (doc.activeElement && doc.activeElement !== doc.body)) { pending = null; watch.disconnect(); return; }
    if (enter(pending)) { pending = null; watch.disconnect(); }
  });
  win.addEventListener('keydown', (e) => {
    pending = null;
    if (captured) return;
    const dir = arrowOf(e);
    if (dir) { e.preventDefault(); step(dir); return; }
    const back = !e.defaultPrevented && e.key !== 'Escape'
      && isBackKey({ key: e.key, alt: e.altKey, ctrl: e.ctrlKey, meta: e.metaKey, editing: editing(origin(e)) });
    if (back) { e.preventDefault(); send({ key: e.key }); }
  });
  // Nothing to focus in it (yet): focus passes on through the frame, or
  // waits for the screen to draw.
  const arrive = (dir) => {
    if (enter(dir)) return;
    pending = dir;
    watch.observe(doc.body, { childList: true, subtree: true });
    send({ edge: dir });
  };
  win.addEventListener('message', (m) => {
    if (m.source !== win.parent || !m.data) return;
    const { palantarrFocus: dir, palantarrKey: key } = m.data;
    if (DIRECTIONS.has(dir)) arrive(dir);
    // An arrow is pressed too, not a step at once: the screen may use it.
    else if (ARROWS[key] || key === 'Enter' || key === 'Escape') press(doc, key);
  });
  keepFocus(doc);
  if (DIRECTIONS.has(into) && doc.hasFocus()) arrive(into);
}

/** Follows the pads connected to `win`, pressing their keys, while any are
 *  (`used` is told of each press); while something takes the input, only
 *  its exit chord, sent to it. */
function followPads(win, used) {
  const before = new Map();
  let polling = false;
  const poll = () => {
    const pads = [...(win.navigator.getGamepads?.() || [])].filter(Boolean);
    const captor = win.document.querySelector(`[${CAPTURES_INPUT}]`);
    for (const pad of pads) {
      const now = pad.buttons.map((b) => b.pressed);
      const { keys, exit } = padActions(before.get(pad.index), now, !!captor);
      for (const key of keys) press(win.document, key);
      if (keys.length) used();
      if (exit) captor.dispatchEvent(new CustomEvent(EXIT_EVENT, { bubbles: true }));
      before.set(pad.index, now);
    }
    polling = pads.length > 0;
    if (polling) win.requestAnimationFrame(poll);
    else before.clear();
  };
  win.addEventListener('gamepadconnected', () => { if (!polling) { polling = true; win.requestAnimationFrame(poll); } });
}

/** Whether a key was pressed inside what takes the input. */
const capturedBy = (e) => (e.composedPath?.() || []).some((n) => n.nodeType === 1 && n.hasAttribute(CAPTURES_INPUT));

/** Turns on arrow, Back and pad navigation in `win`; `back` goes back a
 *  route, and `padUsed` is told whenever a pad presses something. */
export function startSpatialNav(win, back = () => win.history.back(), padUsed = () => {}) {
  const doc = win.document;
  // Escape closes what's open (its own handlers); only with nothing open
  // is it Back. Seen before those handlers run, so a closing one isn't Back.
  let wasOpen = false;
  win.addEventListener('keydown', () => {
    wasOpen = !!doc.querySelector(OPEN) || doc.body.classList.contains('nav-open')
      || doc.body.classList.contains('with-inspector');
  }, true);
  win.addEventListener('keydown', (e) => {
    if (e.defaultPrevented || capturedBy(e)) return;
    const mods = { alt: e.altKey, ctrl: e.ctrlKey, meta: e.metaKey };
    const dir = arrowOf(e);
    if (dir) {
      if (move(doc, dir)) e.preventDefault();
      return;
    }
    if (ARROWS[e.key]) return;
    // Escape from a frame closes what's open in the shell, never goes back:
    // it may have closed something of the frame's own.
    if (e.key === 'Escape' && origin(e).tagName === 'IFRAME') return;
    if (wasOpen || !isBackKey({ key: e.key, ...mods, editing: editing(origin(e)) })) return;
    e.preventDefault();
    back();
  });
  keepFocus(doc);
  followPads(win, padUsed);
}
