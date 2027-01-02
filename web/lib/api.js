// palantarr API client: one set of calls (`api.calendar()`, `api.plugins()`,
// …) resolved against whichever backend is active, decided per call:
//
//   demo mode (?demo=1)       → demo.js, over assets/demo/           (GitHub Pages)
//   server URL configured     → fetch() that server                  (desktop app, static host)
//   else                      → fetch() same origin                  (the web pod)
//
// palantarr has no in-process service (the
// desktop app is a window onto a server), so there's no Tauri invoke path.

import * as demo from './demo.js';
import { loadPluginImagesFrom, pluginImagePath, readWithProgress } from './el.js';
import { segments } from './paths.js';
import { randomHex } from './random.js';
import { watched } from './waiting.js';

const INSTANCE_KEY = 'palantarr-instance-url';
const DEMO_KEY = 'palantarr-demo';
const API = '/api/v1';

// ── Demo mode ─────────────────────────────────────────────────────────
// A backend-free mode for static hosting: the landing page opens the app at
// `app.html?demo=1`. demo.js answers in the server's place: sample data, and
// what a visitor changes in it, for their visit only.
let _demo = null;

/** True when running against the static demo fixtures. `?demo=1` turns it on
 *  for the session (so in-app navigation, which drops the query, keeps it). */
export function isDemo() {
  if (_demo !== null) return _demo;
  let on = false;
  try {
    const q = /(?:^|[?&])demo=1(?:&|$)/.test(location.search || '');
    let stored = false;
    try { stored = sessionStorage.getItem(DEMO_KEY) === '1'; } catch { /* told: storage blocked, so not kept */ }
    if (q) { try { sessionStorage.setItem(DEMO_KEY, '1'); } catch { /* told: storage blocked, so not kept */ } }
    on = q || stored;
  } catch { on = false; } // told: no address to read, so no demo
  _demo = on;
  return on;
}

/** Leave demo mode (back to a real server). */
export function exitDemo() {
  demo.forget();
  try { sessionStorage.removeItem(DEMO_KEY); } catch { /* told: storage blocked, so nothing kept */ }
  location.href = location.pathname;
}

/** Where what this browser remembers is kept: past the visit, but in the
 *  demo. Null where storage is blocked. */
export function browserStore() {
  try { return isDemo() ? globalThis.sessionStorage : globalThis.localStorage; } catch { return null; } // told: storage blocked
}

// ── Where the server is ───────────────────────────────────────────────
/** The configured server URL (no trailing slash), or '' for same origin. The
 *  user's choice wins; otherwise the deployment's default from env.js. */
export function getInstanceUrl() {
  const stored = localStorage.getItem(INSTANCE_KEY);
  const url = stored != null ? stored : (window.__PALANTARR_ENV__?.instanceUrl || '');
  return url.replace(/\/+$/, '');
}

/** The origin the API is at: the instance's, else the page's (the web pod,
 *  the demo). In the desktop app the page is the app's own files, not there. */
export function apiOrigin() {
  if (isDemo()) return location.origin;
  const url = getInstanceUrl();
  try {
    return url ? new URL(url, location.href).origin : location.origin;
  } catch {
    return location.origin;
  }
}

export function setInstanceUrl(url) {
  const clean = (url || '').trim().replace(/\/+$/, '');
  if (clean) localStorage.setItem(INSTANCE_KEY, clean);
  else localStorage.removeItem(INSTANCE_KEY);
}

export function isDesktop() {
  // The app's window says so on every page it opens (its init script).
  return typeof window !== 'undefined' && window.__PALANTARR_SHELL__ != null;
}

// ── Inside the app (desktop or phone) ─────────────────────────────────
// The app's window opens a server's own page, so the server's login and
// same-origin /api work as they do in a browser. Which server, or this
// device's own, is the device's choice (device.js).

/** The app's home page URL when inside the app, else null. */
export function shellHome() {
  return (typeof window !== 'undefined' && window.__PALANTARR_SHELL__?.home) || null;
}

/** Opens the app's home page anew, at `hash`. From the home itself only the
 *  part after its # may differ, which loads nothing: loaded again. */
export function openHome(hash = '') {
  const [to, from] = [new URL(shellHome()), new URL(location.href)];
  to.hash = hash;
  from.hash = hash;
  location.replace(to.href);
  if (hash && to.href === from.href) location.reload();
}

/** Inside the app, on its own home (not a server's page). */
export function onShellHome() {
  const home = shellHome();
  if (!home) return false;
  try { return new URL(home).origin === location.origin; } catch { return false; }
}

/** The address as a server origin with a scheme, or null. */
export function serverOrigin(url) {
  const raw = (url || '').trim();
  if (!raw) return null;
  try {
    const u = new URL(/^[a-z][a-z0-9+.-]*:\/\//i.test(raw) ? raw : 'https://' + raw);
    if (u.protocol !== 'https:' && u.protocol !== 'http:') return null;
    return u.origin + u.pathname.replace(/\/+$/, '');
  } catch { return null; }
}

/** Does anything answer at the address? A server behind a login answers
 *  with its sign-in, which a cross-origin request can't read, so only
 *  reaching it is checked. */
export async function reachable(url, ms = 5000) {
  const ctl = new AbortController();
  const timer = setTimeout(() => ctl.abort(), ms);
  try {
    // told: by who asks, from the answer; no status can be read across origins.
    await fetch(url + '/', { mode: 'no-cors', cache: 'no-store', signal: ctl.signal });
    return true;
  } catch { return false; } finally { clearTimeout(timer); } // told: by who asks
}

/** Opens a server's own page in this window: at the frontend `profile`, if
 *  given (a path: a login is never told what's after a #), and with large
 *  controls, `large`, as chosen in the app's setup. `trust`, what the user
 *  said of its certificates: the page marks itself while they aren't checked. */
export function openServer(url, { profile = null, large = false, trust = null } = {}) {
  const said = [large ? 'large=on' : '', trust ? `unchecked=${trust.unchecked ? 'on' : 'off'}` : ''].filter(Boolean).join('&');
  location.assign(`${url}/${profile ? `f/${encodeURIComponent(profile)}/` : ''}${said ? `?${said}` : ''}`);
}

/** A frontend's path (`/f/<slug>`) becomes its place in the app
 *  (`#f/<slug>`), unless the address already has one. */
export function frontendFromAddress() {
  const at = new URL(location.href);
  const slug = at.pathname.match(/^\/f\/([a-z0-9][a-z0-9-]{0,47})\/?$/i)?.[1];
  if (!slug) return;
  at.pathname = '/';
  if (!at.hash) at.hash = `f/${slug.toLowerCase()}`;
  history.replaceState(null, '', at);
}

/** Back to the app's home, to choose another server. */
export function chooseServer() {
  const home = shellHome();
  if (home) location.assign(home + '?choose=1');
}

/** Where data comes from, for the sidebar badge. */
export function mode() {
  if (isDemo()) return 'demo';
  if (shellHome() && !onShellHome()) return 'remote';
  const url = getInstanceUrl();
  const local = window.__PALANTARR_ENV__?.localServerUrl || '';
  if (url && (!local || url !== local.replace(/\/+$/, ''))) return 'remote';
  return isDesktop() ? 'desktop' : 'web';
}

/** Is a palantarr server answering at our own origin? Distinguishes the web
 *  pod, or a server's page inside the app (yes), from a static host or the
 *  app's own home (no). */
export async function sameOriginServer() {
  if (onShellHome()) return false;
  try {
    const res = await watched('GET /health', fetch(API + '/health'));
    if (!res.ok) return false;
    const body = await res.json();
    return body && body.service === 'palantarr-server';
  } catch { return false; } // told: by the page asking for a server's address
}

// Active custom frontend slug (set when rendering `/f/<slug>` or `#f/<slug>`).
let _activeFrontend = null;
export function setActiveFrontend(slug) {
  _activeFrontend = slug ? String(slug).trim().toLowerCase() : null;
}
export function getActiveFrontend() {
  return _activeFrontend;
}
function frontendHeaders() {
  return _activeFrontend ? { 'X-Palantarr-Frontend': _activeFrontend } : {};
}

// Active public anonymous frontend slug (set when rendering `/p/<slug>` or `#p/<slug>`).
let _publicFrontend = null;
export function setPublicFrontend(slug) {
  _publicFrontend = slug ? String(slug).trim().toLowerCase() : null;
}

// ── W3C traceparent generation ────────────────────────────────────────
// Each API call starts a W3C trace (`00-<traceId>-<spanId>-01`) so one user
// action links browser -> web pod -> server -> plugins in Tempo and Loki.
let _lastTraceId = '';

export function newTraceContext() {
  const traceId = randomHex(16);
  const spanId = randomHex(8);
  _lastTraceId = traceId;
  return { traceId, traceparent: `00-${traceId}-${spanId}-01` };
}

export function lastTraceId() {
  return _lastTraceId;
}

// ── Requests ──────────────────────────────────────────────────────────

/** The error for a request the login answered, its session over. */
const signedOut = () => new Error('Signed out: reload to sign in again');

/** Fetches `url`, the server's. A login in front sends one signed out on to
 *  its own page: never followed, which would post what's being saved there,
 *  and fail as whatever that page makes of it. One that waits long for its
 *  answer is said (lib/waiting.js), unless `quiet`: nobody waits for it, or
 *  it takes its time by nature. */
async function fetchServer(url, { quiet = false, ...opts } = {}) {
  const what = `${opts.method || 'GET'} ${new URL(url, location.href).pathname}`;
  const res = await watched(what, fetch(url, { ...opts, redirect: 'manual' }), { show: !quiet });
  // The server says why in JSON: a 401 without is the login's.
  const refused = res.status === 401 && !(res.headers.get('content-type') || '').includes('json');
  if (res.type === 'opaqueredirect' || refused) throw signedOut();
  return res;
}

/** Why the server refused with `res`: its own words, the permission an
 *  admin hasn't approved (`permission`), or, on a device following a
 *  server, that this needs it (`needsServer`, its address; `signIn` when
 *  it wants the user signed in again). */
async function refusal(res, traceId) {
  let b = null;
  try { b = await res.json(); } catch { /* told: not JSON, so its status says it */ }
  const err = Object.assign(new Error((b && b.error) || `HTTP ${res.status}`), { status: res.status });
  if (traceId) err.traceId = traceId;
  if (b && typeof b.permission === 'string') err.permission = b.permission;
  if (b && typeof b.needs_server === 'string') Object.assign(err, { needsServer: b.needs_server, signIn: !!b.sign_in });
  return err;
}

/** Fetches a plugin's UI file response, handling demo mode and auth headers. */
async function pluginUiResponse(plugin, path) {
  const url = isDemo()
    ? await demo.uiFile(plugin, path)
    : _publicFrontend
      ? `${getInstanceUrl()}${API}/public/frontends/${encodeURIComponent(_publicFrontend)}/ui/${encodeURIComponent(plugin)}/${segments(path)}`
      : `${getInstanceUrl()}${API}/plugins/${encodeURIComponent(plugin)}/ui/${segments(path)}`;
  const headers = isDemo()
    ? {}
    : _publicFrontend
      ? { traceparent: newTraceContext().traceparent }
      : { ...frontendHeaders(), traceparent: newTraceContext().traceparent };
  const res = await fetchServer(url, { headers });
  if (!res.ok) throw await refusal(res);
  return res;
}

/** A plugin's UI file (a module's source), as text: the server sends it as
 *  text/plain, so it never runs from its URL. In demo mode, a static file,
 *  as JavaScript. `here`: only
 *  if the plugin runs here, not one a server followed answered for. */
async function pluginUiText(plugin, path, { here = false } = {}) {
  const res = await pluginUiResponse(plugin, path);
  if (here && res.headers.get('x-palantarr-runs-on')) throw new Error(`${plugin} no longer runs here: reload`);
  const type = res.headers.get('content-type') || '';
  if (!/^\s*(text\/plain|text\/javascript|application\/javascript)\b/i.test(type)) {
    throw type.includes('html') ? signedOut() : new Error(`not a module (${type})`);
  }
  return res.text();
}

/** Any static UI asset of a plugin as raw bytes + content type. */
async function pluginUiBytes(plugin, path, onProgress) {
  const res = await pluginUiResponse(plugin, path);
  const contentType = res.headers.get('content-type') || 'application/octet-stream';
  if (contentType.includes('text/html')) throw signedOut();
  const bytes = onProgress ? await readWithProgress(res, onProgress) : new Uint8Array(await res.arrayBuffer());
  return { bytes, content_type: contentType };
}

/** URL for a file under a plugin's /v1/docs/ (used for embedded images and
 *  fetching markdown). In demo mode, from assets/demo/docs/<plugin>/. */
export function pluginDocUrl(plugin, path) {
  return isDemo()
    ? new URL(`../assets/demo/docs/${encodeURIComponent(plugin)}/${segments(path)}`, import.meta.url).href
    : `${getInstanceUrl()}${API}/plugins/${encodeURIComponent(plugin)}/docs/${segments(path)}`;
}

/** URL for a plugin theme stylesheet under /v1/ui/<stylesheet>. */
export function pluginThemeUrl(plugin, stylesheet) {
  if (isDemo()) {
    return new URL(`../assets/demo/ui/${encodeURIComponent(plugin)}/${segments(stylesheet)}`, import.meta.url).href;
  }
  if (_publicFrontend) {
    return `${getInstanceUrl()}${API}/public/frontends/${encodeURIComponent(_publicFrontend)}/ui/${encodeURIComponent(plugin)}/${segments(stylesheet)}`;
  }
  return `${getInstanceUrl()}${API}/plugins/${encodeURIComponent(plugin)}/ui/${segments(stylesheet)}`;
}

/** A plugin's image path (`/api/v1/plugins/<id>/images/<ref>`) as the page
 *  loads it: in demo mode, the demo's copy, assets/demo/images/<id>/<ref>
 *  (.github/scripts/demo-files.mjs makes them), its query aside. */
export function pluginImageUrl(path) {
  if (!isDemo()) return path;
  const [plugin, , ...ref] = path.split('?')[0].slice(`${API}/plugins/`.length).split('/');
  return new URL(`../assets/demo/images/${plugin}/${ref.join('/')}`, import.meta.url).href;
}
loadPluginImagesFrom(pluginImageUrl);

/** A plugin's image (`/api/v1/plugins/<id>/images/…`) as a Blob, fetched
 *  with this window's login: for a framed screen, whose own requests go
 *  without it. Anything else of the API is refused. */
export async function pluginImage(path) {
  const own = pluginImagePath(path);
  if (!own) throw new Error('not a plugin image');
  const res = await fetchServer(isDemo() ? pluginImageUrl(own) : getInstanceUrl() + own, { headers: isDemo() ? {} : frontendHeaders() });
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  const blob = await res.blob();
  if (!blob.type.startsWith('image/')) throw new Error(`not an image: ${blob.type || 'no type'}`);
  return blob;
}

/** URL for a single downloadable media asset (`GET /api/v1/downloads/.../file/{asset_id}`). */
export function downloadFileUrl(plugin, mediaType, itemId, assetId) {
  return `${getInstanceUrl()}${API}/downloads/${encodeURIComponent(plugin)}/${encodeURIComponent(mediaType)}/${encodeURIComponent(itemId)}/file/${segments(assetId)}`;
}

/** URL for a streaming `.zip` bundle of an item's assets (`GET /api/v1/downloads/.../bundle`). */
export function downloadBundleUrl(plugin, mediaType, itemId, roles) {
  const base = `${getInstanceUrl()}${API}/downloads/${encodeURIComponent(plugin)}/${encodeURIComponent(mediaType)}/${encodeURIComponent(itemId)}/bundle`;
  const list = Array.isArray(roles) ? roles.filter(Boolean) : [];
  return list.length ? `${base}?roles=${encodeURIComponent(list.join(','))}` : base;
}

/** A download's URL (downloadFileUrl, downloadBundleUrl) asked otherwise. */
export const itemDownload = {
  /** By the app's address, whatever the media address's rule. */
  byApp: (url) => asked(url, 'app'),
  /** { url, expires_in }: where it's fetched from, by a grant. */
  grant: async (url) => {
    const res = await fetchServer(asked(url, 'grant'), { headers: { ...frontendHeaders(), traceparent: newTraceContext().traceparent } });
    if (!res.ok) throw await refusal(res);
    return res.json();
  },
};
const asked = (url, by) => `${url}${url.includes('?') ? '&' : '?'}by=${by}`;

/** Fetches a protected download endpoint with active dev/frontend headers and
 *  triggers a browser or desktop (Tauri) file save dialog; `onBytes(got)`,
 *  when given, as it comes. */
export async function triggerDownload(url, fallbackFilename = 'download', onBytes = null) {
  // Elsewhere (the media address) a grant is all it takes: nothing else goes.
  const elsewhere = new URL(url, location.href).origin !== apiOrigin();
  const headers = elsewhere ? {} : { ...frontendHeaders(), traceparent: newTraceContext().traceparent };
  const res = await fetchServer(url, { headers, ...(elsewhere ? { credentials: 'omit', referrerPolicy: 'no-referrer' } : {}) });
  if (!res.ok) throw await refusal(res);
  const cd = res.headers.get('content-disposition') || '';
  const utf8Match = cd.match(/filename\*=UTF-8''([^;\s]+)/i);
  const asciiMatch = cd.match(/filename="([^"]+)"/i);
  let filename = fallbackFilename;
  if (utf8Match && utf8Match[1]) {
    try { filename = decodeURIComponent(utf8Match[1]); } catch { filename = fallbackFilename; }
  } else if (asciiMatch && asciiMatch[1]) {
    filename = asciiMatch[1];
  }
  const blob = onBytes ? await blobOf(res.body, onBytes) : await res.blob();
  const href = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = href;
  a.download = filename;
  a.style.display = 'none';
  document.body.appendChild(a);
  a.click();
  setTimeout(() => {
    a.remove();
    URL.revokeObjectURL(href);
  }, 1500);
}

/** What `body` streams, as a Blob, telling `onBytes` how much came. Gathered
 *  into Blobs as it comes: the browser may keep those on disk. */
async function blobOf(body, onBytes) {
  const [reader, whole] = [body.getReader(), []];
  let [parts, held, got] = [[], 0, 0];
  for (;;) {
    const { value, done } = await reader.read();
    if (value) {
      parts.push(value);
      held += value.length;
      onBytes(got += value.length);
    }
    if (done || held > 2 ** 24) {
      whole.push(new Blob(parts));
      [parts, held] = [[], 0];
    }
    if (done) return new Blob(whole);
  }
}

/** Resolves a branding logo URL returned by `/api/v1/branding` against the active server. */
export function brandingLogoUrl(logoUrl) {
  if (!logoUrl) return null;
  if (/^https?:\/\//i.test(logoUrl)) return logoUrl;
  return `${getInstanceUrl()}${logoUrl}`;
}

/** A plugin's documentation file (markdown), as text. */
async function pluginDocText(plugin, path) {
  const headers = isDemo() ? {} : { ...frontendHeaders(), traceparent: newTraceContext().traceparent };
  const res = await fetchServer(pluginDocUrl(plugin, path), { cache: 'no-cache', headers });
  if (!res.ok) throw await refusal(res);
  const type = res.headers.get('content-type') || '';
  if (/html/.test(type)) throw signedOut();
  return res.text();
}

// The same GET asked again while it's under way (the shell, Home and the
// Doctor's indicator all ask at once) shares its answer; each caller gets
// its own copy to change.
const underway = new Map();
async function request(path, opts = {}) {
  if ((opts.method || 'GET') !== 'GET' || isDemo()) return send(path, opts);
  const key = JSON.stringify([getInstanceUrl(), path, opts.query || null, !!opts.publicAnon, frontendHeaders()]);
  let answer = underway.get(key);
  if (!answer) {
    answer = send(path, opts).finally(() => underway.delete(key));
    underway.set(key, answer);
  }
  const got = await answer;
  return got == null ? got : structuredClone(got);
}

// An NDJSON answer (`application/x-ndjson`) is the list of its lines, each
// handed to `onLine` as it arrives; in the demo its fixture is that list.
async function send(path, { method = 'GET', query, body, publicAnon = false, onLine, keepalive = false, quiet = false } = {}) {
  if (isDemo()) {
    const got = await demo.answer(method, path, { query, body });
    if (onLine && Array.isArray(got)) got.forEach(onLine);
    return got;
  }

  let url = getInstanceUrl() + API + path;
  if (query) {
    const qs = new URLSearchParams(Object.entries(query).filter(([, v]) => v != null && v !== '')).toString();
    if (qs) url += '?' + qs;
  }
  const trace = newTraceContext();
  const headers = (publicAnon || _publicFrontend)
    ? { traceparent: trace.traceparent }
    : { ...frontendHeaders(), traceparent: trace.traceparent };
  const opts = { method, headers, keepalive, quiet };
  if (body !== undefined) {
    const bytes = body instanceof Blob;
    headers['Content-Type'] = bytes ? 'application/octet-stream' : 'application/json';
    opts.body = bytes ? body : JSON.stringify(body);
  }
  const res = await fetchServer(url, opts);
  const serverTrace = res.headers.get('x-trace-id');
  if (serverTrace) _lastTraceId = serverTrace;
  if (!res.ok) throw await refusal(res, serverTrace || trace.traceId);
  if (res.status === 204) return null;
  // Behind a login, an expired session answers with the login page, not JSON.
  const type = res.headers.get('content-type') || '';
  if (!type.includes('json')) throw signedOut();
  return type.includes('ndjson') ? readLines(res.body, onLine) : res.json();
}

/** Where a viewer's sessions are. */
const viewerSessions = (plugin, viewerId) => `/viewers/${encodeURIComponent(plugin)}/${encodeURIComponent(viewerId)}/sessions`;

async function readLines(body, onLine = () => {}) {
  const lines = [];
  const take = (text) => {
    if (!text.trim()) return;
    const line = JSON.parse(text);
    lines.push(line);
    onLine(line);
  };
  const reader = body.pipeThrough(new TextDecoderStream()).getReader();
  let rest = '';
  for (;;) {
    const { value, done } = await reader.read();
    if (done) break;
    const parts = (rest + value).split('\n');
    rest = parts.pop();
    parts.forEach(take);
  }
  take(rest);
  return lines;
}

/** What answers at `base` (blank: this server), within 5 seconds, without
 *  this window's login when it's another: `{ health, me }`, or `{ problem }`
 *  (`timeout`, `unreachable` with `message`, `http` with `status`,
 *  `signed-out`, `not-palantarr`). */
async function probe(base) {
  const ctl = new AbortController();
  const timer = setTimeout(() => ctl.abort(), 5000);
  let health;
  try {
    const res = await fetch(base + API + '/health', { signal: ctl.signal, credentials: base ? 'omit' : 'same-origin' });
    const type = res.headers.get('content-type') || '';
    // Behind a login, a signed-out request is sent on to the login page.
    if (res.ok && !type.includes('json')) return { problem: res.redirected ? 'signed-out' : 'not-palantarr' };
    if (!res.ok) return { problem: 'http', status: res.status };
    health = await res.json().catch(() => null); // told: not JSON is not-palantarr, below
  } catch (e) {
    return e.name === 'AbortError' ? { problem: 'timeout' } : { problem: 'unreachable', message: e.message || String(e) };
  } finally { clearTimeout(timer); }
  if (!health || health.service !== 'palantarr-server') return { problem: 'not-palantarr' };
  const me = await (base ? fetch(base + API + '/me', { credentials: 'omit' }).then((r) => r.json()) : request('/me'))
    .catch((e) => { console.warn("Couldn't read who you'd be there:", e); return null; });
  return { health, me };
}

export const api = {
  /** { status, service, version, commit } */
  health: () => request('/health'),
  probe,
  /** Resolved instance branding (`app_name`, `has_custom_logo`, `logo_url`, `logo_animation`, `default_theme`, lock flags). */
  branding: () => request('/branding'),
  /** Updates admin branding settings (`PUT /api/v1/branding`, admins only). */
  saveBranding: (update) => request('/branding', { method: 'PUT', body: update }),
  /** Admin overview of custom frontends, group locks, and plugin premade templates. */
  frontends: () => request('/frontends'),
  /** Creates a custom frontend (admins). */
  createFrontend: (fe) => request('/frontends', { method: 'POST', body: fe }),
  /** Updates a custom frontend by slug (admins). */
  updateFrontend: (slug, patch) => request('/frontends/' + encodeURIComponent(slug), { method: 'PUT', body: patch }),
  /** Deletes a custom frontend by slug (admins). */
  deleteFrontend: (slug) => request('/frontends/' + encodeURIComponent(slug), { method: 'DELETE' }),
  /** One-click enable or clone of a plugin's premade frontend template (admins). */
  enablePremadeFrontend: (plugin, id, opts = {}) =>
    request(`/frontends/premade/${encodeURIComponent(plugin)}/${encodeURIComponent(id)}`, { method: 'POST', body: opts }),
  /** Replaces per-group frontend lock-in rules (admins). */
  saveFrontendLocks: (locks) => request('/frontends/locks', { method: 'PUT', body: { locks } }),
  /** Runtime bootstrap payload for a custom frontend (`/f/<slug>`). */
  frontendBootstrap: (slug) => request(`/frontends/${encodeURIComponent(slug)}/bootstrap`),
  /** Unauthenticated bootstrap payload for a public frontend (`/p/<slug>`). */
  publicFrontendBootstrap: (slug) => request(`/public/frontends/${encodeURIComponent(slug)}/bootstrap`, { publicAnon: true }),
  /** { id, name, signed_in } */
  me: () => request('/me'),
  /** { health, checks[], checked_at }, once every check has answered; each
   *  check to `onCheck` as it does. `fresh` asks plugins' own checks again
   *  rather than take their last answers. */
  doctor: async ({ fresh = false, onCheck } = {}) => {
    const query = fresh ? { fresh: 'true' } : undefined;
    const lines = onCheck
      ? await send('/doctor', { query, onLine: (l) => { if (l.id) onCheck(l); } })
      : await request('/doctor', { query, quiet: true });
    const checks = lines.filter((l) => l.id);
    const { health, checked_at } = lines.find((l) => !l.id) || { health: 'unknown', checked_at: null };
    return { health, checks, checked_at };
  },
  /** Runs a check's fix (admins): { ok, message }. */
  doctorFix: (id) => request('/doctor/fix/' + encodeURIComponent(id), { method: 'POST' }),
  /** Live plugins: their manifests, URLs and last heartbeat. */
  plugins: () => request('/plugins'),
  /** { views[], slots[], fills[] }: what the live plugins add to the app, in the order shown. */
  contributions: () => request('/contributions'),
  /** A plugin's settings, as an admin sees them (secrets only as set or not). */
  pluginSettings: (plugin) => request('/plugins/' + encodeURIComponent(plugin) + '/settings'),
  /** Stores settings for a plugin: { id: value, or null to clear }. */
  savePluginSettings: (plugin, values) => request('/plugins/' + encodeURIComponent(plugin) + '/settings', { method: 'PUT', body: { values } }),
  /** Says whose a plugin's upstream account is (a user's id, or null for
   *  nobody's): its settings, as they're then. */
  savePluginAccount: (plugin, user) => request('/plugins/' + encodeURIComponent(plugin) + '/account', { method: 'PUT', body: { user } }),
  /** Tests one candidate entry of a testable list setting (admins). */
  testPluginSetting: (plugin, id, entry, keep_index) =>
    request(`/plugins/${encodeURIComponent(plugin)}/settings/${encodeURIComponent(id)}/test`, {
      method: 'POST',
      body: { entry, ...(keep_index != null ? { keep_index } : {}) },
    }),
  /** { plugins: [{ plugin, name, documents, running }] }: what `plugin` can
   *  take over of those it replaces (admins). */
  replacedPlugins: (plugin) => request(`/plugins/${encodeURIComponent(plugin)}/replaces`),
  /** Moves all that `from` keeps to `plugin` (admins). */
  takeOver: (plugin, from) => request(`/plugins/${encodeURIComponent(plugin)}/replaces/${encodeURIComponent(from)}`, { method: 'POST' }),
  /** Sets a plugin's UI isolation mode (`default`, `in_app`, or `framed`, admins). */
  setPluginTrust: (plugin, ui_mode) => request('/plugins/' + encodeURIComponent(plugin) + '/trust', { method: 'PUT', body: { ui_mode } }),
  /** { users[], groups[] }: everyone seen, and the groups, each `{ id,
   *  label, builtin, permissions[] }` (who manages users). */
  users: () => request('/users'),
  /** Puts a user in a group (admins only). */
  expectUser: (id, group) => request(`/users/${encodeURIComponent(id)}/expected`, { method: 'PUT', body: { group } }),
  /** Forgets who was expected: they'd start as anyone does. */
  unexpectUser: (id) => request(`/users/${encodeURIComponent(id)}/expected`, { method: 'DELETE' }),
  /** Puts a user in a group. */
  setGroup: (id, group) => request('/users/' + encodeURIComponent(id), { method: 'PUT', body: { group } }),
  /** Makes a group, `{ label, permissions[] }`: it, with its id (who manages users). */
  makeGroup: (group) => request('/groups', { method: 'POST', body: group }),
  /** Changes a group's label or permissions; what's left out stays. */
  changeGroup: (id, change) => request('/groups/' + encodeURIComponent(id), { method: 'PUT', body: change }),
  /** Removes a group nobody is in. */
  removeGroup: (id) => request('/groups/' + encodeURIComponent(id), { method: 'DELETE' }),
  /** A plugin's UI file, as text (a view's or component fill's module). */
  pluginUi: (plugin, path, opts) => pluginUiText(plugin, path, opts),
  pluginUiBytes: (plugin, path, onProgress) => pluginUiBytes(plugin, path, onProgress),
  /** A plugin's documentation file, as markdown text. */
  pluginDoc: (plugin, path) => pluginDocText(plugin, path),
  /** A call from a plugin's screen to its own backend, for the signed-in user. */
  pluginApp: (plugin, method, path, query, body) => {
    const m = String(method || 'GET').toUpperCase();
    // The server routes these two only: anything else would be lost.
    if (m !== 'GET' && m !== 'POST') return Promise.reject(new Error(`a plugin's app takes GET or POST, not ${m}`));
    if (_publicFrontend) {
      if (m !== 'GET') return Promise.reject(new Error('Read-only public frontend: mutations are not allowed'));
      return request(`/public/frontends/${encodeURIComponent(_publicFrontend)}/app/${encodeURIComponent(plugin)}/${segments(path)}`, {
        method: 'GET', query, publicAnon: true,
      });
    }
    return request(`/plugins/${encodeURIComponent(plugin)}/app/${segments(path)}`, { method: m, query, body });
  },
  /** A declarative fill's data ({ kind: 'stat' | 'list', … }); `context`
   *  names the item for a fill in an item.* slot. */
  fill: (plugin, id, context) => (_publicFrontend
    ? request(`/public/frontends/${encodeURIComponent(_publicFrontend)}/fills/${encodeURIComponent(plugin)}/${encodeURIComponent(id)}`, {
      query: context, publicAnon: true,
    })
    : request(`/fills/${encodeURIComponent(plugin)}/${encodeURIComponent(id)}`, { query: context })),
  /** Media types the live plugins offer, with which plugins offer each. */
  mediaTypes: () => request('/media-types'),
  /** A service's live providers in the admin's order, each on or off. */
  providers: (service) => request(`/providers/${encodeURIComponent(service)}`),
  /** Replaces a service's provider order and switches (admins). */
  saveProviders: (service, prefs) => request(`/providers/${encodeURIComponent(service)}`, { method: 'PUT', body: prefs }),
  /** Turns a plugin that offers no service on or off (admins): `{ enabled }`. */
  switchPlugin: (plugin, enabled) => request(`/plugins/${encodeURIComponent(plugin)}/switch`, { method: 'PUT', body: { enabled } }),
  /** What the live plugins ask for, and what's approved (admins). */
  brokerGrants: () => request('/broker/grants'),
  /** Approves (`true`), revokes (`false`), or resets (`null`) one of a
   *  plugin's grants (admins); a program's (`runs.<program>`) is approved
   *  at its `path` on this machine. */
  setBrokerGrant: (consumer, capability, approved, path) =>
    request(`/broker/grants/${encodeURIComponent(consumer)}/${encodeURIComponent(capability)}`, {
      method: 'PUT', body: path ? { approved, path } : { approved },
    }),
  /** { following, last_tried, last_synced, pending, error, sign_in,
   *  refused_places[] }: a device's server keeping a copy of another, how its
   *  sync goes (`following` null: it keeps none; `sign_in`: the user has to
   *  sign in there again; `passed_places`: { plugin, left, stands }, a place
   *  further on that gave way to one reached later; `refused_places`:
   *  { plugin, media_type, item_id, error }, where they got to in items it
   *  wouldn't take). */
  syncStatus: () => request('/sync/status'),
  /** A sync pass now, then its status (as syncStatus). */
  syncNow: ({ look = false } = {}) => request(`/sync/now${look ? '?look=true' : ''}`, { method: 'POST' }),
  /** Installs, or updates, a plugin that server offers this device's user;
   *  then the status (as syncStatus), whose `plugins` say how it goes. */
  takePlugin: (plugin) => request(`/sync/plugins/${encodeURIComponent(plugin)}`, { method: 'POST' }),
  /** Stops a plugin installed here and removes it, what it stored too. */
  removePlugin: (plugin) => request(`/host/plugins/${encodeURIComponent(plugin)}`, { method: 'DELETE' }),
  /** { server, user, permissions[], media_types[] }: the server a device
   *  follows (`server` null: none), as its user is there, as last seen. */
  followed: () => request('/followed'),
  /** { keeping, items[], total_bytes, permissions[] }: what a device keeping a copy of its
   *  server keeps offline, each `{ plugin, media_type, item_id, title,
   *  size_bytes, files, kept_at, missing[], progress }` (`keeping` false:
   *  it keeps nothing), and what the user may do on that server. */
  kept: () => request('/kept'),
  /** Starts keeping an item of the server followed offline; then as kept(). */
  keep: (plugin, mediaType, id) => request(`/kept/${encodeURIComponent(plugin)}/${encodeURIComponent(mediaType)}/${encodeURIComponent(id)}`, { method: 'PUT' }),
  /** Sets the user's rules for what's kept without asking; then as kept(). */
  keepRules: (rules) => request('/kept/rules', { method: 'PUT', body: rules }),
  /** Removes a kept item's files and art from this device. */
  unkeep: (plugin, mediaType, id) => request(`/kept/${encodeURIComponent(plugin)}/${encodeURIComponent(mediaType)}/${encodeURIComponent(id)}`, { method: 'DELETE' }),
  /** Declared scheduled jobs across live plugins and recent run history. */
  jobs: () => request('/jobs'),
  /** { details[] }: what a run's message counts, a line each (admins with
   *  `run_fixes`); only a job's last run has any (`run.details`, how many). */
  jobRunDetails: (id) => request(`/jobs/runs/${encodeURIComponent(id)}`),
  /** Manually runs one scheduled job immediately (admins with `run_fixes`). */
  runJob: (plugin, id) => request(`/jobs/${encodeURIComponent(plugin)}/${encodeURIComponent(id)}/run`, { method: 'POST', quiet: true }),
  /** { start, end, entries[], failures[] }: every calendar-capable plugin, merged. */
  calendar: (start, end, mediaType) => request('/calendar', { query: { start, end, ...(mediaType ? { media_types: mediaType } : {}) } }),
  /** The merged library a page at a time: { fields, rows, total, offset,
   *  limit, facets, failures }. `query`: types, plugins (comma-separated),
   *  q (words, and `<field>:<value>` terms: `genre:horror author:"a b"`),
   *  have (yes|no), filter.<field>, sort, dir, group, limit, offset. */
  libraryPage: (query) => request('/library/page', { query }),
  /** { tags[] }: the signed-in user's own tags, each once, for offering as they type. */
  userTags: () => request('/tags'),
  /** Puts the user's `tag` on `item` (a library row: its media_type and
   *  external_ids), or with `on` false takes it off. */
  tagItem: (tag, item, on = true) => request('/tags/' + encodeURIComponent(tag), {
    method: on ? 'PUT' : 'DELETE',
    body: { media_type: item.media_type, external_ids: item.external_ids || {} },
  }),
  /** { counts: [{ media_type, total, available }], failures[] }: how big each library is. */
  librarySummary: () => request('/library/summary'),
  /** { results[], failures[] }: what the search-capable plugins found. */
  search: (q, mediaType) => request('/search', { query: { q, media_types: mediaType } }),
  /** { assets[] }: downloadable assets (primary files, subtitles, artwork, metadata) for an item. */
  itemAssets: (plugin, mediaType, itemId) =>
    request(`/downloads/${encodeURIComponent(plugin)}/${encodeURIComponent(mediaType)}/${encodeURIComponent(itemId)}/assets`),
  /** { url, expires_in }: short-lived single-asset grant URL for a sandboxed component viewer. */
  assetGrant: (plugin, mediaType, itemId, assetId, by = null) =>
    request(`/downloads/${encodeURIComponent(plugin)}/${encodeURIComponent(mediaType)}/${encodeURIComponent(itemId)}/grant/${segments(assetId)}`, { method: 'POST', query: { by } }),
  /** { url }: resolved launch URL for a Link viewer, for its own plugin's
   *  item `itemId`. */
  openViewer: (plugin, viewerId, itemId, mediaType) =>
    request(`/viewers/${encodeURIComponent(plugin)}/${encodeURIComponent(viewerId)}/open`, {
      query: { item: itemId, media_type: mediaType },
    }),
  /** { available, missing }: whether a viewer can open an item of `types`
   *  now, by its plugin's own check (`missing` what it says it lacks). */
  viewerAvailable: (plugin, viewerId, types = []) =>
    request(`/viewers/${encodeURIComponent(plugin)}/${encodeURIComponent(viewerId)}/available?types=${encodeURIComponent(types.join(','))}`),
  /** { state: 'started', id, url, alive_every_secs, inputs }, { state:
   *  'full', message }, or in the demo { state: 'recorded', url, needs }
   *  (a recording of one, and what a real one takes): `item` (`{ plugin, media_type, item_id }`) opened in a
   *  session viewer, on a screen of `size` ({ width, height }), from `place`
   *  ({ position, cursor, finished }) if the user got anywhere. */
  startSession: (plugin, viewerId, item, size, place, by = null) => request(viewerSessions(plugin, viewerId), { method: 'POST', query: { by }, body: { item, size, place } }),
  /** { state: 'running' } or { state: 'ended', message }: it's open still. */
  keepSession: (plugin, viewerId, id) =>
    request(`${viewerSessions(plugin, viewerId)}/${encodeURIComponent(id)}/alive`, { method: 'POST' }),
  /** Ends a session; `leaving` the page, asked so that it's sent still. */
  endSession: (plugin, viewerId, id, { leaving = false } = {}) =>
    request(`${viewerSessions(plugin, viewerId)}/${encodeURIComponent(id)}`, { method: 'DELETE', keepalive: leaving }),
  /** { items[], failures[] }: merged playback/reading progress for an item. */
  itemProgress: (plugin, mediaType, itemId) =>
    request(`/progress/${encodeURIComponent(plugin)}/${encodeURIComponent(mediaType)}/${encodeURIComponent(itemId)}`),
  /** { updated[], failures[] }: broadcast playback/reading progress to all offering plugins. */
  saveItemProgress: (plugin, mediaType, itemId, update) =>
    request(`/progress/${encodeURIComponent(plugin)}/${encodeURIComponent(mediaType)}/${encodeURIComponent(itemId)}`, { method: 'PUT', body: update }),
  /** The signed-in user's settings: a JSON object, {} until saved. */
  settings: () => request('/settings'),
  /** Change only the keys in `patch` (a null removes one). Returns them all, as saved. */
  patchSettings: (patch) => request('/settings', { method: 'PATCH', body: patch }),
  /** Instance-wide admin default Home layout, or null when unset. */
  homeDefault: () => request('/home/default'),
  /** { address, certificates[], from_mb, types{}, out_of_reach,
   *  set_by_deployment[] }: the address large media comes by, if it has one. */
  mediaAddress: () => request('/media-address'),
  /** Keeps what of it is an admin's to set; answers the whole. */
  saveMediaAddress: (rule) => request('/media-address', { method: 'PUT', body: rule }),
  /** Replace (or clear with null) the instance-wide default Home layout (admins). */
  saveHomeDefault: (layout) => request('/home/default', { method: 'PUT', body: layout }),
  /** Their settings as an export file (an object, to download as JSON). */
  exportSettings: () => request('/settings/export'),
  /** An export file's contents into the signed-in user: `replace` makes it the
   *  whole of their settings, otherwise only what they lack is added.
   *  { settings, replaced } */
  importSettings: (bundle, replace) =>
    request('/settings/import', { method: 'POST', query: { replace: replace ? 'true' : null }, body: bundle }),
  /** What the server keeps of the user's, for them to take away: how much of
   *  each, what isn't given and why (`left_out`), who couldn't say
   *  (`unasked`), and what was brought back and waits (`waiting`). */
  myData: () => request('/my-data'),
  /** All of it but the parts `leaveOut` names (`parts` of `myData`) as a
   *  file, saved; `onBytes(got)` as it comes. */
  takeMyData: (leaveOut, onBytes) => (isDemo()
    ? Promise.reject(new Error('not in the demo: it needs a server'))
    : triggerDownload(`${getInstanceUrl()}${API}/my-data/archive?leave_out=${encodeURIComponent(leaveOut.join(','))}`, 'my-data.zip', onBytes)),
  /** The part of such a file at `at` of its `size` bytes: `{ got }` of it. */
  sendMyData: (part, at, size) => request('/my-data/upload', { method: 'PUT', query: { at: String(at), size }, body: part }),
  /** The file sent, brought back; `onLine` for each step as it's done. */
  bringMyData: (onLine) => request('/my-data/bring', { method: 'POST', onLine }),
  /** Another look for the titles of what waits, as bringMyData. */
  matchMyData: (onLine) => request('/my-data/match', { method: 'POST', onLine }),
  /** Storage of the user's own: what plugins reach (`offered`), what they
   *  linked and how its copies went (`linked`), never a secret of it. */
  ownStorage: () => request('/my-data/storage'),
  /** Whether copies aren't reaching it, or there's none and could be. */
  storageTrouble: () => request('/my-data/storage/trouble'),
  /** Links one ({ plugin, kind, values, options }), once it's seen to work. */
  linkStorage: (link) => request('/my-data/storage', { method: 'POST', body: link }),
  /** Another sign-in (`values`), or when and how (`options`). */
  changeStorage: (id, change) => request(`/my-data/storage/${encodeURIComponent(id)}`, { method: 'PATCH', body: change }),
  /** Forgets it; the copies there stay. */
  unlinkStorage: (id) => request(`/my-data/storage/${encodeURIComponent(id)}`, { method: 'DELETE' }),
  /** Begins a copy: ownStorage says how far it is. */
  copyToStorage: (id) => request(`/my-data/storage/${encodeURIComponent(id)}/copy`, { method: 'POST' }),
  /** { copies[] }: the whole copies there, the newest first. */
  storageCopies: (id) => request(`/my-data/storage/${encodeURIComponent(id)}/copies`),
  /** Brings the copy named back, as bringMyData. */
  bringCopy: (id, copy, onLine) => request(`/my-data/storage/${encodeURIComponent(id)}/bring`, { method: 'POST', body: { copy }, onLine }),
  /** An uncaught UI error, into the server's log. Never throws. */
  logClientError: (e) => request('/client-error', { method: 'POST', body: e })
    .catch((err) => console.warn("Couldn't send an error to the server's log:", err, e)),
};

/** Subscribes to live server-sent plugin events (`GET /api/v1/events`).
 *  Returns an unsubscribe function; no-op in demo mode. */
export function subscribeEvents(onEvent) {
  if (isDemo() || typeof EventSource === 'undefined') return () => {};
  const es = eventsAt('/events', onEvent);
  return () => es.close();
}

/** The server's events at `path`, each to `onEvent`. */
function eventsAt(path, onEvent) {
  const es = new EventSource(getInstanceUrl() + API + path);
  es.onmessage = (msg) => {
    try {
      const ev = JSON.parse(msg.data);
      if (ev && typeof onEvent === 'function') onEvent(ev);
    } catch (e) {
      console.error("Couldn't take an event from the server:", e);
    }
  };
  return es;
}

/** How long a log that broke off is left before it's asked for again. */
const LOG_AGAIN_MS = 3000;

/** Follows the server's log (`GET /api/v1/log`): `onEntries({ began, whole,
 *  entries })` with what's kept, then with more as it's logged; `onBreak()`
 *  while the server doesn't answer, asked again until it does;
 *  `onEnd(error)` when it answers, but won't give it. Returns what stops it. */
export function followLog({ onEntries, onBreak, onEnd }) {
  if (isDemo()) {
    request('/log').then(onEntries, onEnd);
    return () => {};
  }
  let es = null;
  let timer = 0;
  let stopped = false;
  let refused = 0;
  const open = () => {
    es = eventsAt('/log', (batch) => { refused = 0; onEntries(batch); });
    es.onerror = async () => {
      onBreak();
      // The browser asks again by itself, unless what answered isn't the log.
      if (es.readyState !== EventSource.CLOSED) return;
      const up = await api.health().then(() => true, () => false); // told: onBreak has said so
      if (stopped) return;
      refused = up ? refused + 1 : 0;
      if (refused < 2) { timer = setTimeout(open, LOG_AGAIN_MS); return; }
      console.error("The server answers, but doesn't give its log");
      onEnd(new Error('the server refused it, or your sign-in ran out'));
    };
  };
  open();
  return () => { stopped = true; clearTimeout(timer); es.close(); };
}

/** `url`, trimmed, when it's a web link (http or https, as the browser
 *  parses it, so case, tabs and newlines can't disguise another scheme),
 *  else null. */
export function webLink(url) {
  if (typeof url !== 'string') return null;
  const text = url.trim();
  let parsed;
  try { parsed = new URL(text); } catch { return null; }
  return parsed.protocol === 'http:' || parsed.protocol === 'https:' ? text : null;
}

/** Open a web link outside the app (the desktop app's webview would
 *  otherwise navigate away from palantarr); anything else, a plugin's
 *  `javascript:` included, isn't opened. */
export function openExternal(url) {
  const link = webLink(url);
  if (link) window.open(link, '_blank', 'noopener');
}

/** The merged views of the server followed, as `api` asks this one's: what
 *  the screens of its plugins shown on this device see. */
export const followedViews = {
  calendar: (start, end, mediaType) => request('/followed/calendar', { query: { start, end, media_types: mediaType } }),
  libraryPage: (query) => request('/followed/library/page', { query }),
  search: (q, mediaType) => request('/followed/search', { query: { q, media_types: mediaType } }),
  mediaTypes: () => request('/followed/media-types'),
  userTags: () => request('/followed/tags'),
};
