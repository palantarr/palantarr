// A framed plugin screen's policies: its content security policy, and what
// its iframe may use (`allow`).

/** The document a framed screen runs in, and the address the same one has
 *  for a viewer with threads (web/nginx.conf.template). */
const FRAME = 'frame.html';
export const THREADS_FRAME = 'frame-threads.html';

/** The whole address of a frame's document, from the page's `base`. */
export const frameDocument = (base, threads = false) => new URL(threads ? THREADS_FRAME : FRAME, base).href;

const ORIGIN = /^https:\/\/[a-z0-9]([a-z0-9.-]*[a-z0-9])?(:\d{1,5})?$/i;
const STREAM_ORIGIN = /^wss?:\/\/[a-z0-9]([a-z0-9.-]*[a-z0-9])?(:\d{1,5})?$/i;
const MEDIA_ORIGIN = /^https?:\/\/[a-z0-9]([a-z0-9.-]*[a-z0-9])?(:\d{1,5})?$/i;

/** The frame's policy: its module from a blob: URL (the frame document
 *  imports what the shell sends it), inline styles, images only as inline
 *  data or blob: URLs (a plugin's images come through the host: the frame's
 *  own requests go without the login), and nothing else: no fetch, no
 *  sockets, no further scripts, no image URL to carry data out. A signed
 *  plugin's declared https origins (the server passes them on only for
 *  signed plugins) are the one exception: its screens may fetch from those,
 *  and only those. Viewer frames may additionally pass `mediaOrigin` (the
 *  app's own origin) so `<video>`, `<audio>` and Range fetches can stream
 *  short-lived asset grant URLs, and `mediaAddress`, the server's own for
 *  those, if it has one. */
export function framePolicy(origins, { mediaOrigin = null, mediaAddress = null } = {}) {
  const isViewer = viewer(mediaOrigin);
  const parts = [
    "default-src 'none'",
    isViewer ? "script-src blob: 'wasm-unsafe-eval'" : "script-src blob:",
    isViewer ? "style-src 'unsafe-inline' blob:" : "style-src 'unsafe-inline'",
    "img-src data: blob:",
    "font-src data:",
  ];
  const connect = (Array.isArray(origins) ? origins : []).filter((o) => typeof o === 'string' && ORIGIN.test(o));
  if (isViewer) {
    const media = [mediaOrigin, ...another(mediaAddress)];
    parts.push(`media-src blob: ${media.join(' ')}`);
    parts.push('worker-src blob:');
    for (const src of ['blob:', 'data:', ...media]) {
      if (!connect.includes(src)) connect.push(src);
    }
  }
  if (connect.length) parts.push(`connect-src ${connect.join(' ')}`);
  return parts.join('; ');
}

/** The policy of the player a session viewer opens in: palantarr's own
 *  module, and the app's address by WebSocket (`streamOrigin`), nothing else;
 *  the server's address for media (`mediaAddress`) the same way, if it has
 *  one; in the demo, the recordings at `mediaOrigin` too. */
export function sessionPolicy(streamOrigin, { mediaOrigin = null, mediaAddress = null } = {}) {
  if (!STREAM_ORIGIN.test(streamOrigin)) throw new Error(`not an address for a stream: ${streamOrigin}`);
  if (mediaOrigin !== null && !viewer(mediaOrigin)) throw new Error(`not an address for a recording: ${mediaOrigin}`);
  const policy = `default-src 'none'; script-src blob:; style-src 'unsafe-inline'; connect-src ${[streamOrigin, ...another(mediaAddress).map((at) => at.replace(/^http/, 'ws'))].join(' ')}`;
  return mediaOrigin ? `${policy}; media-src ${mediaOrigin}` : policy;
}

/** What a frame's iframe may use: a viewer's (given `mediaOrigin`, or a
 *  session's `streamOrigin`) full screen, autoplay and gamepads; any other
 *  frame, nothing. */
export function frameAllow({ mediaOrigin = null, streamOrigin = null } = {}) {
  return viewer(mediaOrigin) || STREAM_ORIGIN.test(streamOrigin) ? 'fullscreen; autoplay; gamepad' : null;
}

/** The server's address for media, if it has one: an origin, or refused. */
function another(mediaAddress) {
  if (mediaAddress === null) return [];
  if (!viewer(mediaAddress)) throw new Error(`not an address for media: ${mediaAddress}`);
  return [mediaAddress];
}

/** Whether `mediaOrigin` makes a frame a viewer's. */
function viewer(mediaOrigin) {
  return typeof mediaOrigin === 'string' && MEDIA_ORIGIN.test(mediaOrigin);
}
