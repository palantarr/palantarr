// Whether a viewer with threads can open here. Threads share memory, and
// shared memory is a precise clock: so an admin approves them, and its frame
// is loaded from an address of its own (`THREADS_FRAME`: frame.html, sent
// with the one header that has the browser put it in a process of its own).
// The page can't see which process a frame is in: Android's browsers put
// frames together by how much memory there is, so there it's not offered.

import { THREADS_FRAME, frameDocument } from './frame-policy.js';
import { viewerOf, viewerKey } from './viewers.js';

/** How long the frame may take to answer. */
const ANSWERS_MS = 5000;

const onAndroid = (nav) => /android/i.test(`${(nav.userAgentData && nav.userAgentData.platform) || ''} ${nav.userAgent || ''}`);

/** Asks an empty frame, sandboxed as a viewer's is, whether the browser
 *  isolates it. One that isn't palantarr's document never answers. */
export function askFrame(doc = document, wait = ANSWERS_MS) {
  return new Promise((resolve) => {
    const view = doc.defaultView;
    const iframe = Object.assign(doc.createElement('iframe'), { hidden: true, src: frameDocument(doc.baseURI, true) });
    iframe.setAttribute('sandbox', 'allow-scripts');
    const done = (can) => {
      clearTimeout(timer);
      view.removeEventListener('message', heard);
      iframe.remove();
      resolve(can);
    };
    const heard = (e) => {
      if (e.source === iframe.contentWindow && e.origin === 'null' && e.data && typeof e.data.palantarrThreads === 'boolean') done(e.data.palantarrThreads);
    };
    const timer = setTimeout(() => {
      console.warn(`${THREADS_FRAME} didn't answer: no threads here`);
      done(false);
    }, wait);
    view.addEventListener('message', heard);
    iframe.addEventListener('load', () => iframe.contentWindow.postMessage({ palantarrThreads: true }, '*'));
    doc.body.append(iframe);
  });
}

let asked = null;

/** Why `viewer`, which has threads, can't open here; null when it can.
 *  `approved`: the viewers whose threads an admin approved. */
export async function threadsMissing(viewer, approved, { secure = globalThis.isSecureContext, nav = navigator, ask = askFrame } = {}) {
  if (!(approved || []).includes(viewerOf(viewerKey(viewer)))) return "an admin hasn't approved its threads (Plugins, in its permissions)";
  if (!secure) return 'it needs a secure address (https)';
  if (onAndroid(nav)) return "it isn't offered on Android: its screen can't be kept apart there";
  asked ||= ask();
  if (await asked) return null;
  return "this browser can't run it: it needs a frame of its own process (Chrome or Edge on a computer can)";
}

/** Forgets what the browser answered (for tests). */
export const askAgain = () => { asked = null; };
