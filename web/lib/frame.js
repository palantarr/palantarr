// A plugin's screen in a sandboxed frame: an iframe with scripts but no
// origin of its own (no `allow-same-origin`), so it can't read the app's
// cookies, storage or page, and a content security policy with no network
// at all, so everything it gets comes through the host API (lib/host.js)
// over postMessage. The shell fetches the screen's module (one ES module
// file) and sends it to the frame's document (frame.html) with the app's
// look and theme.

import { el, failed, toast } from './dom.js';
import { screenClosing, viewerLoading } from './el.js';
import { partFailed, screenFailed } from './followed.js';
import { HOST_API_VERSION, HOST_CALLS, framedHost, importModule, moduleSource } from './host.js';
import { shellArgs } from './frame-calls.js';
import { frameAllow, frameDocument, framePolicy, sessionPolicy } from './frame-policy.js';
import { frameLook, frameStyles } from './frame-styles.js';
import { onZoomChange } from './large.js';
import { randomHex } from './random.js';
import { PLAYER, SESSION_CALLS, recordingOrigin, streamOrigin } from './sessions.js';
import { DIRECTIONS, leaveFrame, wentInto } from './spatial.js';
import { mediaRule } from './media-address.js';
import { frameZoom, pageZoom } from './zoom.js';

/** Keys a frame passes on to the shell: Escape, and Back. */
const BACK_KEYS = new Set(['Escape', 'Backspace', 'BrowserBack', 'GoBack']);

let screenOrigins = {};

/** The origins each plugin's framed screens may reach (contributions'
 *  `connect`). */
export function setScreenSources(byPlugin) {
  screenOrigins = byPlugin && typeof byPlugin === 'object' ? byPlugin : {};
}

/** A plugin's frame policy (see `frame-policy.js`). */
export function cspFor(plugin, opts) {
  return framePolicy(screenOrigins[plugin], opts);
}

/** The page's look now, as a frame's root (`frame-styles.js`). */
const look = () => frameLook(getComputedStyle(document.documentElement), getComputedStyle(document.body).fontFamily, frameZoom(document, pageZoom(document)));

// What the frame document (frame.html) is sent once it
// has loaded: everything it runs, as data, so it needs no inline script.
function screenFor({ module, kit, nav, element, host, calls, csp, nonce, captures }) {
  return {
    version: HOST_API_VERSION,
    nonce,
    calls,
    csp,
    styles: [frameStyles(document.styleSheets)],
    look: look(),
    kept: host.kept(),
    host: { user: host.user, doctor: !!host.doctor, branding: host.branding || null, context: host.context, params: host.params || {} },
    kit,
    nav,
    module,
    element,
    captures,
  };
}

// One listener for every frame: a message counts only if it comes from a
// frame the shell made, still showing what it was given (an opaque origin)
// and showing the nonce that document was sent.
// (A frame's window exists only once it's in the page, so it's matched here,
// as messages arrive.)
const frames = new Set(); // { iframe, host }
addEventListener('message', async (e) => {
  let f = null;
  for (const x of frames) {
    // Forgotten once it has been in the page and left it.
    if (x.iframe.isConnected) x.shown = true;
    else if (x.shown) { frames.delete(x); continue; }
    if (x.iframe.contentWindow === e.source) f = x;
  }
  if (!f) return;
  if (e.origin !== 'null' || !e.data || e.data.palantarr !== HOST_API_VERSION || e.data.nonce !== f.nonce) return;
  f.heard = true;
  const { id, call, args, height, key, repeat, edge, closing } = e.data;
  // Its answer to being closed (letGo, below).
  if (typeof closing === 'boolean') { if (f.closed) f.closed(closing); f.closed = null; return; }
  if (typeof height === 'number') { f.iframe.style.height = Math.min(Math.max(height, 0), 4000) + 'px'; return; }
  // Escape or Back pressed in the frame (frame.html passes them on): as if
  // pressed on the frame in the shell's page, for the shell's own handlers.
  if (BACK_KEYS.has(key)) {
    f.iframe.dispatchEvent(new KeyboardEvent('keydown', { key, repeat: repeat === true, bubbles: true, cancelable: true }));
    return;
  }
  // An arrow with nowhere to go in the frame: on from it in the shell.
  if (DIRECTIONS.has(edge)) { leaveFrame(f.iframe, edge); return; }
  if (!f.calls.includes(call)) return;
  // Progress on the way, for a call the frame gave a callback (frame-calls.js).
  const report = (loaded, total) => e.source.postMessage({ palantarr: HOST_API_VERSION, id, progress: [loaded, total] }, '*');
  let reply;
  try {
    reply = { palantarr: HOST_API_VERSION, id, result: await f.host[call](...shellArgs(args, report)) };
  } catch (err) {
    reply = { palantarr: HOST_API_VERSION, id, error: String((err && err.message) || err) };
  }
  // The frame's origin is opaque: '*' is the only target that reaches it.
  // It asked from an opaque origin (checked above), so it's still ours.
  e.source.postMessage(reply, '*');
});

// The look again, to every frame shown, whenever the page's changes: a
// theme chosen (the root's data-theme), a plugin theme's sheet loaded or
// removed, the system's scheme turned. Otherwise a frame keeps the colours
// it started with, and a scheme apart from the page's paints a backdrop.
let watching = false;
function watchLook() {
  if (watching) return;
  watching = true;
  let queued = false;
  const resend = () => {
    if (queued) return;
    queued = true;
    requestAnimationFrame(() => {
      queued = false;
      const message = { palantarrLook: look() };
      for (const f of frames) if (f.iframe.isConnected && f.iframe.contentWindow) f.iframe.contentWindow.postMessage(message, '*');
    });
  };
  new MutationObserver(resend).observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme', 'class', 'style'] });
  new MutationObserver((records) => {
    for (const r of records) for (const n of r.addedNodes) if (n.nodeName === 'LINK') n.addEventListener('load', resend, { once: true });
    resend();
  }).observe(document.head, { childList: true });
  matchMedia('(prefers-color-scheme: dark)').addEventListener('change', resend);
  onZoomChange(resend);
}

// The element helper's and navigation's sources: a frame can't fetch, so
// they're sent.
const sources = new Map();
const source = (file) => {
  if (!sources.has(file)) {
    sources.set(file, fetch(new URL(`./${file}`, import.meta.url)).then((r) => {
      if (!r.ok) throw new Error(`${file}: HTTP ${r.status}`);
      return r.text();
    }).catch((e) => { sources.delete(file); throw e; }));
  }
  return sources.get(file);
};

// Whether the user is typing in one of the shell's fields.
const typing = () => !!(document.activeElement && document.activeElement.matches('input, textarea, select, [contenteditable]'));

// How long a frame has to start before the shell says it didn't.
const FRAME_START_MS = 10000;

/** A plugin's web component, in a sandboxed frame, with `host` to call.
 *  `focus`: the page's main screen (a view), given the focus as it loads
 *  unless the user is typing elsewhere, so its own `focus()` calls work: a
 *  frame without the focus may not take it without the user's gesture.
 *  `captures`: the screen takes the input, so the keys pressed in it are
 *  all its own (lib/spatial.js). `kept`: what to say when it needs its
 *  server, of a title kept here (lib/followed.js keptButNotOpened). `part`: it's
 *  a part of a page, so that it needs its server is a line there.
 *  `session`: it's palantarr's player for a session of the plugin's
 *  (`sessionFrame`). `threads`: a viewer's that has them, approved and
 *  possible here (lib/threads.js). */
export function framed(plugin, ui, host, { title, minHeight = 0, focus = false, mediaOrigin = null, captures = false, kept = null, part = false, session = null, threads = false } = {}) {
  watchLook();
  const iframe = el('iframe', {
    class: 'plugin-frame',
    sandbox: 'allow-scripts',
    allow: frameAllow({ mediaOrigin, streamOrigin: session }),
    referrerpolicy: 'no-referrer',
    title: title || `${plugin}: ${ui.element}`,
    style: minHeight ? `min-height:${minHeight}px` : null,
  });
  const box = el('div', { class: 'plugin-frame-box' });
  loading(box, () => Promise.all([session ? source(ui.module) : moduleSource(plugin, ui.module), source('el.js'), source('spatial.js'), mediaOrigin || session ? mediaRule() : {}]).then(([module, kitText, nav, { address: mediaAddress = null }]) => {
    const nonce = randomHex(16);
    const mine = framedHost(host, plugin);
    const calls = session ? [...HOST_CALLS, ...SESSION_CALLS] : HOST_CALLS;
    const csp = session ? sessionPolicy(session, { mediaOrigin, mediaAddress }) : cspFor(plugin, { mediaOrigin, mediaAddress });
    const screen = screenFor({ module, kit: kitText, nav, element: ui.element, host: mine, calls, csp, nonce, captures: !!captures });
    // Sent once, to the document it loaded; it's opaque, so '*' is the only
    // target that reaches it.
    const frame = { iframe, host: mine, calls, nonce, heard: false };
    iframe.addEventListener('load', () => {
      const dir = wentInto(iframe);
      if (focus && !typing()) iframe.focus();
      iframe.contentWindow.postMessage({ palantarrFrame: screen }, '*');
      if (dir) iframe.contentWindow.postMessage({ palantarrFocus: dir }, '*');
      // A frame reports its height once it's running: one that never does
      // got something else than the frame document (a login page, an
      // error), which the shell can't see into, so it says so.
      setTimeout(() => {
        if (frame.heard || !iframe.isConnected) return;
        box.replaceChildren(failed(`${plugin}'s screen didn't start`, new Error("frame.html didn't load as the app's (signed out, or a proxy in the way?)"), () => location.reload()));
      }, FRAME_START_MS);
    }, { once: true });
    // The frame document loads once. Another load is the screen sending its
    // frame elsewhere (its sandbox can't move the app, only itself): close it
    // rather than show someone else's page inside palantarr's.
    let loads = 0;
    iframe.addEventListener('load', () => {
      if (++loads < 2) return;
      frames.delete(frame);
      box.replaceChildren(el('div', { class: 'notice' }, `${plugin}'s screen tried to leave palantarr, so it was closed.`));
    });
    iframe.src = frameDocument(document.baseURI, threads);
    frames.add(frame);
    box.replaceChildren(iframe);
  }), title || plugin, `${plugin} couldn't load ${ui.module}`, part ? partFailed : (...why) => screenFailed(...why, kept));
  return box;
}

/** palantarr's own player, in a frame of its own, for a session `plugin`
 *  runs: `host` is lib/sessions.js sessionHost's. */
export function sessionFrame(plugin, host, options) {
  return framed(plugin, PLAYER, host, { ...options, session: streamOrigin(), mediaOrigin: recordingOrigin() });
}

/** Loads a screen (`title`) into `box` by `load`, saying so meanwhile, and
 *  if it can't, why, as `shown` draws it, with Retry. */
function loading(box, load, title, message, shown = screenFailed) {
  box.replaceChildren(viewerLoading(`Loading ${title}…`).node);
  load().catch((err) => {
    box.replaceChildren(shown(title, message, err, () => loading(box, load, title, message, shown)));
  });
}

// How long a screen being closed may take to finish (its saves, say)
// before it's closed anyway.
const CLOSING_MS = 15000;

/** Asks `plugin`'s screen in `box` (framed, or in the app) to finish before
 *  it's closed: whether it lets go (lib/el.js screenClosing). One that
 *  hasn't answered in CLOSING_MS is let go, logged and said. */
export function letGo(box, plugin) {
  const frame = [...frames].find((f) => box.contains(f.iframe));
  const ask = () => {
    if (!frame) return screenClosing(box.classList.contains('plugin-in-app') ? box.firstElementChild : null);
    // A frame not running yet has nothing to finish.
    if (!frame.heard || !frame.iframe.contentWindow) return Promise.resolve(true);
    return new Promise((resolve) => {
      frame.closed = resolve;
      frame.iframe.contentWindow.postMessage({ palantarrClosing: true }, '*');
    });
  };
  let timer = null;
  const late = new Promise((resolve) => {
    timer = setTimeout(() => {
      console.error(`${plugin}'s screen didn't finish closing in ${CLOSING_MS / 1000} s: closed anyway`);
      toast(`${plugin} didn't finish closing in time: closed anyway`, true);
      resolve(true);
    }, CLOSING_MS);
  });
  return Promise.race([ask(), late]).finally(() => clearTimeout(timer));
}

// A trusted plugin's screen (signed, or set so by an admin) runs in the app
// itself: its module imported once (lib/host.js), its element given the host
// API as `palantarr`.

/** A trusted plugin's web component, in the page, with `host` to call. */
export function inApp(plugin, ui, host) {
  const box = el('div', { class: 'plugin-in-app' });
  loading(box, () => importModule(plugin, ui.module).then(() => {
    const screen = document.createElement(ui.element);
    screen.palantarr = Object.freeze({ ...host });
    box.replaceChildren(screen);
  }), plugin, `${plugin} couldn't load ${ui.module}`);
  return box;
}

/** A plugin's screen: in the app for a trusted plugin, framed otherwise. */
export function screen(plugin, ui, host, inAppPlugins, options) {
  return (inAppPlugins || []).includes(plugin) ? inApp(plugin, ui, host) : framed(plugin, ui, host, options);
}
