// The element helper: the app's, and every plugin screen's through the host
// API (`palantarr.el`). Self-contained: a framed screen is sent this file's
// source and imports it in its frame.

const PLUGIN_IMAGE = /^\/api\/v1\/plugins\/[^/?#]+\/images\/[^?#]+(\?[^#]*)?$/;

/** Create an element: el('div', { class: 'card', text: 'Hi' }, [child, 'text']).
 *  `class`, `text` and `html` set those; `on<event>` listens; a boolean sets
 *  the property of that name (an attribute present or not, when there's no
 *  property); `value` is set after the children, so a select picks its
 *  option. A null or false attribute or child is left out. */
export function el(tag, attrs = {}, children = []) {
  const node = document.createElement(tag);
  let value;
  for (const [k, v] of Object.entries(attrs || {})) {
    if (v == null) continue;
    if (k === 'class') node.className = v;
    else if (k === 'text') node.textContent = v;
    else if (k === 'html') node.innerHTML = v;
    else if (k === 'value') value = v;
    else if (k.startsWith('on') && typeof v === 'function') {
      const event = k.slice(2).toLowerCase();
      node.addEventListener(event, event === 'click' || event === 'submit' ? held(v) : v);
    }
    // setAttribute(k, false) would still mark a boolean attribute on: its
    // property honours false.
    else if (typeof v === 'boolean') {
      if (k in node) node[k] = v;
      else if (v) node.setAttribute(k, '');
    // An image's plugin image loads from where the app says (the static
    // demo's copy), as `imageSrc` has it.
    } else if (k === 'src' && tag === 'img' && pluginImagePath(v)) node.setAttribute(k, pluginImageUrl(v));
    else node.setAttribute(k, v);
  }
  for (const c of [].concat(children)) if (c != null && c !== false) node.append(c);
  if (value !== undefined) node.value = value;
  return node;
}

/** `handler` of a press, held while the work it returned (a promise) goes
 *  on: pressed twice, a button does its work once. `el` holds every
 *  `onclick` and `onsubmit`, so a handler that changes something returns
 *  its work; one meant to start over at each press (a question asked again)
 *  returns nothing. For a listener added without `el`, through the host API
 *  (`palantarr.held`). */
export function held(handler) {
  let going = false;
  return function press(event) {
    if (going) {
      event.preventDefault();
      event.stopPropagation();
      return undefined;
    }
    const work = handler.call(this, event);
    if (!work || typeof work.then !== 'function') return work;
    going = true;
    return work.finally(() => { going = false; });
  };
}

const UNITS = [['TiB', 2 ** 40], ['GiB', 2 ** 30], ['MiB', 2 ** 20], ['KiB', 1024]];

/** A byte size, as the server writes one (the SDK's `byte_size`): '' for
 *  none. The app's, and every plugin screen's through the host API
 *  (`palantarr.bytes`). */
export function bytes(n) {
  const b = Number(n);
  if (n == null || n === '' || !Number.isFinite(b) || b < 0) return '';
  const unit = UNITS.find(([, size]) => b >= size);
  if (!unit) return `${b} B`;
  const [name, size] = unit;
  return name === 'KiB' ? `${Math.round(b / size)} KiB` : `${(b / size).toFixed(1)} ${name}`;
}

/** A field's value `v` as text, by its declared kind (`f`): a list
 *  comma-joined, a rating to one place, bytes sized; '' for none. The app's, and every
 *  plugin screen's through the host API (`palantarr.fieldText`). */
export function fieldText(f, v) {
  if (v == null || v === '') return '';
  if (Array.isArray(v)) return v.join(', ');
  if (f && f.kind === 'rating' && typeof v === 'number') return v.toFixed(1);
  if (f && f.kind === 'bytes' && typeof v === 'number') return bytes(v);
  return String(v);
}

// --- The library's query terms ---
// `genre:horror author:"Ana Bell" dune`: a term is a declared filterable
// field's id, a colon and a value (quoted for spaces); any other word is
// text. The server's reading (crates/server/src/library_page.rs) is the
// reference: the demo's library page (lib/library-page.js) and the search
// box read with this one.

/** `q`'s words, split at whitespace outside double quotes, their quotes
 *  taken off: each `{ prefix, rest, start, end }`, `prefix` what came
 *  before the first colon outside quotes (and before any quote), else
 *  null; `start` and `end` where the word is in `q`. */
function queryWords(q) {
  const out = [];
  let word = { prefix: null, rest: '', start: 0, end: 0 };
  let quoted = false;
  let started = false;
  let seenQuote = false;
  let at = 0;
  for (const c of q) {
    at += c.length;
    if (!started) word.start = at - c.length;
    if (c === '"') { quoted = !quoted; started = true; seenQuote = true; } else if (/\s/u.test(c) && !quoted) {
      if (started) out.push(word);
      word = { prefix: null, rest: '', start: at, end: at };
      started = false;
      seenQuote = false;
      continue;
    } else if (c === ':' && !quoted && !seenQuote && word.prefix === null) {
      word.prefix = word.rest;
      word.rest = '';
      started = true;
    } else { word.rest += c; started = true; }
    word.end = at;
  }
  if (started) out.push(word);
  return out;
}

/** Word `w` as a term of `fields` (`{ field, value }`), else null. */
function termOf(w, fields) {
  if (w.prefix === null || !w.rest.trim()) return null;
  const f = fields.find((x) => x.filter !== false && x.id.toLowerCase() === w.prefix.toLowerCase());
  return f ? { field: f.id, value: w.rest.trim() } : null;
}

/** Word `w` as text, its prefix put back. */
const wordText = (w) => (w.prefix === null ? w.rest : `${w.prefix}:${w.rest}`);

/** `q`'s terms (`{ field, value }`, `field` the declared id, whatever its
 *  case in `q`) of `fields` (declared, `filter` not false) and its other
 *  `words`. Every plugin screen's through the host API. */
export function queryTerms(q, fields) {
  const terms = [];
  const words = [];
  for (const w of queryWords(String(q || ''))) {
    const t = termOf(w, fields || []);
    if (t) terms.push(t);
    else if (wordText(w)) words.push(wordText(w));
  }
  return { terms, words };
}

/** Term `{ field, value }` as `q` writes it: the value quoted when it has
 *  whitespace; a quote, which no value can hold, left out. Every plugin
 *  screen's through the host API. */
export function termText({ field, value }) {
  const v = String(value).replace(/"/g, '');
  return `${field}:${/\s/u.test(v) ? `"${v}"` : v}`;
}

/** What's typed in a search box (`text`): its whole `terms` (each followed
 *  by whitespace), the `rest` without them, and the `word` being typed at
 *  its end (`{ prefix, rest, start }`, `start` where it is in `rest`; else
 *  null). Every plugin screen's through
 *  the host API. */
export function typedTerms(text, fields) {
  const words = queryWords(String(text || ''));
  const last = words.length && words[words.length - 1].end === text.length ? words[words.length - 1] : null;
  const terms = [];
  const kept = [];
  for (const w of words) {
    const t = w === last ? null : termOf(w, fields || []);
    if (t) terms.push(t);
    else kept.push(w);
  }
  const word = last && { prefix: last.prefix, rest: last.rest, start: last.start };
  if (!terms.length) return { terms, rest: text, word };
  const raws = kept.map((w) => text.slice(w.start, w.end));
  const rest = raws.join(' ') + (kept.length && !last ? ' ' : '');
  if (word) word.start = rest.length - raws[raws.length - 1].length;
  return { terms, rest, word };
}

let suggestions = 0;

/** `input` with a list of suggestions under it, as a combobox:
 *  `options(input, asked)` gives them (`{ label, hint }`, any others kept)
 *  as it's typed in, or on ArrowDown (`asked` true); the arrows move through them, Enter or a click picks one
 *  (`pick(option)`), Escape closes them. Enter with none chosen is the
 *  input's own. The input and its list, to place. Every plugin screen's
 *  through the host API. */
export function suggest(input, options, pick) {
  const id = `suggest-${(suggestions += 1)}`;
  const list = el('ul', { class: 'suggest-list', role: 'listbox', id, hidden: true });
  let shown = [];
  let active = -1;
  input.setAttribute('role', 'combobox');
  input.setAttribute('aria-autocomplete', 'list');
  input.setAttribute('aria-controls', id);
  input.setAttribute('aria-expanded', 'false');
  const mark = (n) => {
    active = n;
    [...list.children].forEach((li, i) => li.setAttribute('aria-selected', String(i === n)));
    if (n >= 0) input.setAttribute('aria-activedescendant', `${id}-${n}`);
    else input.removeAttribute('aria-activedescendant');
  };
  const close = () => {
    list.hidden = true;
    input.setAttribute('aria-expanded', 'false');
    mark(-1);
  };
  const choose = (n) => {
    const o = shown[n];
    close();
    if (o) pick(o);
  };
  const open = (asked) => {
    shown = options(input, asked) || [];
    if (!shown.length) { close(); return; }
    list.replaceChildren(...shown.map((o, n) => el('li', {
      id: `${id}-${n}`, role: 'option', class: 'suggest-option', 'aria-selected': 'false',
      // Before the input's blur: the click still lands.
      onmousedown: (e) => { e.preventDefault(); choose(n); },
    }, [el('span', { text: o.label }), o.hint ? el('span', { class: 'muted text-xs', text: String(o.hint) }) : null])));
    list.hidden = false;
    input.setAttribute('aria-expanded', 'true');
    mark(-1);
  };
  input.addEventListener('input', () => open(false));
  // Moved in the page (a screen drawn again around it), the input is
  // blurred and focused again at once: only a blur that stays closes.
  input.addEventListener('blur', () => setTimeout(() => { if (input.ownerDocument.activeElement !== input) close(); }, 0));
  input.addEventListener('keydown', (e) => {
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (step) {
      e.preventDefault();
      if (list.hidden) open(true);
      else mark(step > 0 ? (active + 1) % shown.length : (active <= 0 ? shown.length : active) - 1);
    } else if (e.key === 'Enter' && !list.hidden && active >= 0) {
      e.preventDefault();
      choose(active);
    } else if (e.key === 'Escape' && !list.hidden) {
      e.preventDefault();
      e.stopPropagation();
      close();
    }
  });
  return el('div', { class: 'suggest' }, [input, list]);
}

/** `path` when it's a plugin's image on the app's API
 *  (`/api/v1/plugins/<id>/images/<ref>`, with any query), else null: what
 *  the shell fetches for a framed screen, and nothing else of the API. */
export function pluginImagePath(path) {
  if (typeof path !== 'string' || !PLUGIN_IMAGE.test(path)) return null;
  try {
    const segs = path.split('?')[0].split('/').slice(1).map(decodeURIComponent);
    return segs.some((s) => s === '' || s === '.' || s === '..') ? null : path;
  } catch {
    return null;
  }
}

// Where the page loads a plugin's image from: its path on the app's image
// proxy, unless the app says otherwise (the static demo's copies, lib/api.js).
let pluginImageUrl = (path) => path;

/** Loads plugin images (`/api/v1/plugins/<id>/images/...`) from where `f`
 *  says, given the path. */
export function loadPluginImagesFrom(f) {
  pluginImageUrl = f;
}

/** A plugin's image URL as the page may load it, else null: a plugin's
 *  image on the app's image proxy (or where `loadPluginImagesFrom` says),
 *  inline `data:image/`, or an absolute http(s) URL elsewhere. Nothing else
 *  of the app's own origin, which the browser asks with the login
 *  (`/oauth2/sign_out`). */
export function imageSrc(url) {
  if (typeof url !== 'string') return null;
  const text = url.trim();
  if (/^data:image\//i.test(text)) return text;
  if (pluginImagePath(text)) return pluginImageUrl(text);
  if (!/^https?:\/\/[^/\\]/i.test(text)) return null;
  let u;
  try { u = new URL(text); } catch { return null; }
  return u.origin !== new URL(location.href).origin || pluginImagePath(u.pathname + u.search) ? text : null;
}

/** One of the app's own files, by its path from the page. */
const isAsset = (src) => typeof src === 'string' && /^assets\/[\w./-]+$/.test(src) && !src.includes('..');

/** A cover's place: its width over its height. */
const COVER = 2 / 3;
/** How far off its place's shape a cover may be and still fill it, cut a
 *  little, rather than leave a thin edge of the place empty. */
const NEAR = 0.1;

/** Has the picture in `img` whole in its place, which is `--w` wide and
 *  `place` its width over its height: as wide or as high as that, the rest
 *  of the place around it, so nothing beside it moves. What's left of the
 *  height is above it, or with `--sit: 0.5` half above and half below. */
function whole(img, place) {
  const shape = img.naturalWidth / img.naturalHeight;
  if (!(shape > 0) || Math.abs(shape / place - 1) <= NEAR) return;
  const style = { height: 'auto', aspectRatio: String(shape) };
  if (shape > place) {
    const spare = `var(--w, 100%) * ${1 / place - 1 / shape}`;
    style.marginTop = `calc(${spare} * var(--sit, 1))`;
    style.marginBottom = `calc(${spare} * (1 - var(--sit, 1)))`;
  } else {
    style.width = `calc(var(--w, 100%) * ${shape / place})`;
    style.flexBasis = 'auto';
    style.marginInline = `calc(var(--w, 100%) * ${(1 - shape / place) / 2})`;
  }
  Object.assign(img.style, style);
}

/** [`picture`], its elements made by `make`. */
export const pictureBy = (make) => (src, { of, instead = () => null, cover, ...attrs }) => {
  const from = isAsset(src) ? src : imageSrc(src);
  if (!from) return instead();
  const failed = (e) => {
    console.error(`no picture for ${of}`, src);
    e.target.replaceWith(...[instead()].filter(Boolean));
  };
  const fits = cover && { onload: (e) => whole(e.target, cover === true ? COVER : cover) };
  return make('img', { alt: '', loading: 'lazy', ...attrs, ...fits, src: from, onerror: failed });
};

/** The picture at `src` (as `imageSrc` allows, or the app's own), with
 *  `attrs`; a `cover` whole in its place, whatever its shape (2:3, or the
 *  width over the height given). Where there's none, what `instead` gives: a node, or null. One
 *  that doesn't load gives way to the same, and is logged as `of`'s. All
 *  art is drawn by it, a plugin screen's through the host API
 *  (`palantarr.picture`). */
export const picture = pictureBy(el);

/** An item (a search result, a library item) as a row: its picture (else
 *  `icon`, its type's), title and
 *  subtitle, then `meta`, an In library tag and `action`; `open`ed by its title, a button whose click covers the
 *  row (`.row-open`). Every plugin screen's through the host API
 *  (`palantarr.itemRow`). */
export function itemRow(r, { icon, meta, open, action }) {
  const typeIcon = () => (icon ? el('img', { class: 'type-icon', src: icon, alt: '' }) : null);
  return el('div', { class: 'row' }, [
    picture(r.image, { of: r.title, class: 'row-thumb', cover: true, instead: typeIcon }),
    el('button', { type: 'button', class: 'row-title row-open', text: r.title, onclick: () => open(r) }),
    r.subtitle ? el('span', { class: 'row-sub', text: r.subtitle }) : null,
    el('span', { class: 'row-meta' }, [
      el('span', { class: 'muted text-xs', text: meta }),
      r.in_library ? el('span', { class: 'tag ok', text: 'In library' }) : null,
      action || null,
    ]),
  ]);
}

/** Where a file came from, as one line: its `release` (the SDK's
 *  `FileRelease`), '' for none. Dates are their day. */
export function provenance(release) {
  const name = release && typeof release === 'object' && String(release.name || '').trim();
  if (!name) return '';
  const day = (at) => (at ? String(at).slice(0, 10) : '');
  return [
    `from ${name}`,
    release.indexer,
    release.quality,
    day(release.grabbed_at) && `grabbed ${day(release.grabbed_at)}`,
    day(release.imported_at) && `imported ${day(release.imported_at)}`,
  ].filter(Boolean).join(' · ');
}

/** The kinds of failure said apart (the SDK's `FailureKind`): any other,
 *  a newer contract's included, is one that didn't answer. */
const KINDS = ['not_set_up', 'refused', 'limited', 'timed_out'];
const kindOf = (f) => (KINDS.includes(f && f.kind) ? f.kind : 'unanswered');

/** The plugins `failures` of `kind` are from, each once: whether it's shown
 *  from what it last had, and when it said to ask again. */
function failedOf(failures, kind) {
  const by = new Map();
  for (const f of failures || []) {
    if (kindOf(f) !== kind) continue;
    const had = by.get(f.plugin) || { stale: false, retryAfter: null };
    by.set(f.plugin, { stale: had.stale || !!f.stale, retryAfter: f.retry_after || had.retryAfter });
  }
  return [...by];
}

/** `at` (an ISO time) as a time today, or a day and time: '' for none. */
function timeOf(at) {
  const d = new Date(at || '');
  if (Number.isNaN(d.getTime())) return '';
  const hm = `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
  return localDay(d) === localDay(new Date()) ? hm : `${localDay(d)} ${hm}`;
}

/** The sources a merged view didn't hear from (its `failures`), as one
 *  line by `name`: those that didn't answer, then those that took too
 *  long; '' for none. Their errors stay out of it: those are deployment
 *  detail, the Doctor's. One not set up, refused or limited isn't among
 *  them. */
export function unansweredText(failures, name = (id) => id) {
  const named = (failed) => failed.map(([id, f]) => `${name(id)}${f.stale ? ' (showing what it last had)' : ''}`);
  const silent = named(failedOf(failures, 'unanswered'));
  const slow = named(failedOf(failures, 'timed_out'));
  return [
    silent.length ? `${silent.length} ${silent.length === 1 ? 'source' : 'sources'} didn't answer: ${silent.join(', ')}.` : '',
    slow.length ? `${slow.join(', ')} took too long.` : '',
  ].filter(Boolean).join(' ');
}

/** A merged view's `failures` as a notice: who didn't answer or took too
 *  long (linking the Doctor when `doctor`); a line for each plugin limited
 *  by what it talks to, saying when it's tried again; and one for each
 *  refused its credentials or not set up yet, with its settings opened by
 *  `settings(id)` when given (an admin's), else saying an admin acts. Null
 *  for none. Every merged view's, through the host API
 *  (`palantarr.unanswered`). */
export function unanswered(failures, { name = (id) => id, doctor = false, settings = null } = {}) {
  const text = unansweredText(failures, name);
  const forAdmin = (id, said, others) => (settings
    ? el('div', {}, [`${said}. `, el('button', { type: 'button', class: 'btn btn-xs', onclick: () => settings(id) }, 'Settings')])
    : el('div', { text: `${said}: ${others}.` }));
  const lines = [
    ...failedOf(failures, 'limited').map(([id, f]) => {
      const at = timeOf(f.retryAfter);
      return el('div', { text: `${name(id)} is limiting requests; trying again ${at ? `after ${at}` : 'later'}.` });
    }),
    ...failedOf(failures, 'refused').map(([id]) => forAdmin(id, `${name(id)} refused palantarr's credentials`, 'an admin sets working ones')),
    ...failedOf(failures, 'not_set_up').map(([id]) => forAdmin(id, `${name(id)} isn't set up yet`, 'an admin sets it up')),
  ];
  if (!text && !lines.length) return null;
  const answered = text ? el('div', {}, [text, doctor ? ' ' : null, doctor ? el('a', { href: '#doctor' }, 'See the Doctor.') : null]) : null;
  return el('div', { class: 'notice' }, [answered, ...lines]);
}

/** A media type's colour: the same hue for the same id, everywhere. */
export function typeColour(id) {
  let h = 0;
  for (const c of String(id)) h = (h * 31 + c.charCodeAt(0)) % 360;
  return `hsl(${h} 55% 58%)`;
}

/** `d`'s day in the local calendar, as YYYY-MM-DD. */
export function localDay(d) {
  return new Date(d.getTime() - d.getTimezoneOffset() * 60000).toISOString().slice(0, 10);
}

const SVG_NS = 'http://www.w3.org/2000/svg';

/** An SVG element with `attrs` set. */
export function svgEl(tag, attrs = {}) {
  const node = document.createElementNS(SVG_NS, tag);
  for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, String(v));
  return node;
}

/** A permission's name, in words: acting for the user with one of theirs,
 *  hearing events, its own programs and files, or using other plugins'
 *  capability. */
export function permissionLabel(permission) {
  const acting = /^acts-with\.(.+)$/.exec(permission);
  if (acting) return `Act for you: ${acting[1].replace(/_/g, ' ')}`;
  const hears = /^hears\.(.+)$/.exec(permission);
  if (hears) return `Hear events: ${hears[1] === '*' ? 'every event' : hears[1]}`;
  const runs = /^runs\.(.+)$/.exec(permission);
  if (runs) return `Use its own program: ${runs[1]}`;
  const fetches = /^fetches\.(.+)$/.exec(permission);
  if (fetches) return `Have files fetched: ${fetches[1]}`;
  return `Use other plugins': ${permission}`;
}

const INSTALL_LABELS = { wasm: 'In-process (wasm)', helm: 'Helm', compose: 'Docker Compose', kubernetes: 'Kubernetes' };

/** How a plugin is installed (its `install.kind`), in words: 'Own service'
 *  for none the server knows. */
export function installLabel(kind) {
  return INSTALL_LABELS[kind] || 'Own service';
}

// --- Viewers ---

/** A screen's own stylesheet, put in the document's head once under `id`
 *  (its plugin's), however often it's asked for. */
export function injectStyle(id, css) {
  if (document.head.querySelector(`style[data-plugin="${id}"]`)) return;
  const style = document.createElement('style');
  style.dataset.plugin = id;
  style.textContent = css;
  document.head.append(style);
}

/** A viewer's loading view, naming its `step`: `{ node, update }`, where
 *  update(step, loaded, total) shows the next step (none keeps the last)
 *  and the bytes so far, with a percent when the total is known. */
export function viewerLoading(step) {
  const stepEl = el('div', { class: 'viewer-loading-step', text: step });
  const bar = el('progress', { class: 'viewer-progress' });
  const detail = el('div', { class: 'muted text-xs' });
  const update = (next, loaded = 0, total = 0) => {
    if (next) stepEl.textContent = next;
    if (total > 0) {
      bar.max = total;
      bar.value = Math.min(loaded, total);
      detail.textContent = `${bytes(loaded)} / ${bytes(total)} (${Math.min(100, Math.round((loaded / total) * 100))}%)`;
    } else {
      bar.removeAttribute('value');
      bar.removeAttribute('max');
      detail.textContent = loaded > 0 ? `${bytes(loaded)} received…` : '';
    }
  };
  return { node: el('div', { class: 'viewer-loading' }, [stepEl, bar, detail]), update };
}

/** A screen's failure: logged, and shown as `message` with its reason and
 *  a Retry that calls `retry` (none without one). */
export function failed(message, error, retry) {
  console.error(`${message}:`, error);
  const reason = (error && error.message) || String(error || 'unknown error');
  return el('div', { class: 'notice viewer-error' }, [
    el('div', { text: `${message}: ${reason}` }),
    retry ? el('button', { class: 'btn btn-xs', type: 'button', onclick: retry, text: 'Retry' }) : null,
  ]);
}

/** `reads` (name → [promise, fallback]), settled: each one's value, or its
 *  fallback when it failed, logged; the names of those that failed; and,
 *  given a `retry`, a `notice` naming them with their reasons and a Retry
 *  calling it (null when none failed). */
export async function readAll(reads, retry) {
  const names = Object.keys(reads);
  const settled = await Promise.allSettled(names.map((n) => reads[n][0]));
  const values = {};
  const down = [];
  const reasons = new Set();
  settled.forEach((r, i) => {
    const name = names[i];
    if (r.status === 'fulfilled') {
      values[name] = r.value;
      return;
    }
    values[name] = reads[name][1];
    down.push(name);
    reasons.add((r.reason && r.reason.message) || String(r.reason || 'unknown error'));
  });
  if (!down.length) return { values, failed: down, notice: null };
  const message = `Couldn't load ${down.join(', ')}`;
  const error = new Error([...reasons].join('; '));
  if (retry) return { values, failed: down, notice: failed(message, error, retry) };
  console.error(`${message}:`, error);
  return { values, failed: down, notice: null };
}

/** A response's body as bytes, read chunk by chunk: onProgress(loaded,
 *  total) after each, total 0 when the response gives no length. */
export async function readWithProgress(response, onProgress = () => {}) {
  const total = Number(response.headers.get('content-length')) || 0;
  const reader = response.body.getReader();
  const chunks = [];
  let loaded = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    chunks.push(value);
    loaded += value.byteLength;
    onProgress(loaded, total);
  }
  const out = new Uint8Array(loaded);
  let at = 0;
  for (const c of chunks) {
    out.set(c, at);
    at += c.byteLength;
  }
  return out;
}

/** `url`'s bytes, fetched with `init` and read with progress (see
 *  readWithProgress); a failed answer is an error, naming its status only
 *  (a grant URL carries its token). */
export async function fetchWithProgress(url, onProgress, init) {
  const response = await fetch(url, init);
  if (!response.ok) throw new Error(`HTTP ${response.status}`);
  return readWithProgress(response, onProgress);
}

/** The first `count` bytes at `url`, or all of a shorter file, and no more
 *  read whether or not the server answers a range; a failed answer is an
 *  error, as fetchWithProgress's. */
export async function fetchStart(url, count) {
  const response = await fetch(url, { headers: { Range: `bytes=0-${count - 1}` } });
  if (!response.ok) throw new Error(`HTTP ${response.status}`);
  const reader = response.body.getReader();
  const start = new Uint8Array(count);
  let got = 0;
  while (got < count) {
    const { done, value } = await reader.read();
    if (done) break;
    start.set(value.subarray(0, count - got), got);
    got += value.byteLength;
  }
  await reader.cancel();
  return start.subarray(0, Math.min(got, count));
}

/** A saver for progress through `save` (the host's saveItemProgress) that
 *  never interrupts: a failure is logged, and told through `notify` once
 *  per run of failures. */
export function progressSaver(save, notify) {
  let failing = false;
  return (progress) => save(progress).then(() => { failing = false; }, (err) => {
    console.error('Could not save progress:', err);
    if (!failing) notify(`Could not save your progress: ${(err && err.message) || err}`);
    failing = true;
  });
}

/** A viewer's saved place, read through `read` (the host's itemProgress):
 *  its items, and whether to save. One that can't be read is logged, starts
 *  from the beginning and saves nothing over it, with a notice whose Retry
 *  calls `retry` (to open the viewer again). */
export async function savedProgress(read, retry) {
  try {
    const answer = await read();
    return { items: (answer && answer.items) || [], saving: true, notice: null };
  } catch (err) {
    console.error('Could not read the saved place:', err);
    const reason = (err && err.message) || String(err || 'unknown error');
    const notice = el('div', { class: 'notice viewer-error' }, [
      el('div', { text: `Couldn't read your saved place (${reason}): starting at the beginning, and not saving over it.` }),
      el('button', { class: 'btn btn-xs', type: 'button', onclick: retry, text: 'Retry' }),
    ]);
    return { items: [], saving: false, notice };
  }
}

/** The event a screen's element gets as it's closed (a viewer's overlay):
 *  `detail.waitUntil(promise)` keeps it open until the promise settles, and
 *  one resolving to false holds the close (the screen says why, and how to
 *  try again). */
export const CLOSING_EVENT = 'palantarr:closing';

/** Tells `screen` (an element, or null) it's being closed: whether it lets
 *  go, once what it handed to waitUntil has settled. */
export async function screenClosing(screen) {
  if (!screen) return true;
  const waits = [];
  screen.dispatchEvent(new CustomEvent(CLOSING_EVENT, { detail: { waitUntil: (p) => { waits.push(p); } } }));
  const settled = await Promise.allSettled(waits);
  return settled.every((s) => s.status !== 'fulfilled' || s.value !== false);
}

/** Copies `text` to the clipboard, over plain http too, where a browser has
 *  no clipboard API, and in a frame, which may not use it; an error when the
 *  browser doesn't allow it. */
export async function copyText(text) {
  if (navigator.clipboard) {
    try {
      await navigator.clipboard.writeText(text);
      return;
    } catch (e) {
      console.warn('The clipboard API was refused, copying as a selection:', e);
    }
  }
  const box = el('textarea', {}, text);
  Object.assign(box.style, { position: 'fixed', opacity: '0' });
  document.body.appendChild(box);
  box.select();
  const copied = document.execCommand('copy');
  box.remove();
  if (!copied) throw new Error("the browser didn't allow copying");
}

/** One kept value over `get()` (text or null) and `set(text or null)`:
 *  `{ get, set, getJson, setJson }`; a null set removes it. */
export function valueSlot(get, set) {
  return {
    get,
    set,
    // told: a value that isn't JSON was never kept by setJson.
    getJson: () => { try { return JSON.parse(get() ?? 'null'); } catch { return null; } },
    setJson: (value) => set(value == null ? null : JSON.stringify(value)),
  };
}

/** How long something may take before it's said. */
const SLOW_MS = 10_000;

/** Watches what's waited for, by the clock, timers and log given it: one
 *  that takes past `slowMs` is logged by name, as `waiting`, and once it's
 *  settled, as `done`. */
export function watcher({ slowMs = SLOW_MS, waiting = 'no answer from the server', done = 'answered', now = () => Date.now(), later = setTimeout, cancel = clearTimeout, warn = (m) => console.warn(m) } = {}) {
  const slow = new Set();
  const listeners = new Set();
  const changed = () => listeners.forEach((fn) => fn([...slow]));
  return {
    /** Calls `fn` with those waited for as they change: `[{ what, since }]`. */
    onChange(fn) { listeners.add(fn); },
    /** `answer`, watched as `what`. `show: false`: one that takes its time
     *  by nature (a job run by hand) is logged only. */
    async watch(what, answer, { show = true } = {}) {
      const request = { what, since: now() };
      let late = false;
      const timer = later(() => {
        late = true;
        warn(`${what}: ${waiting} after ${Math.round((now() - request.since) / 1000)} s, still waiting`);
        if (show) { slow.add(request); changed(); }
      }, slowMs);
      try {
        const got = await answer;
        if (late) warn(`${what}: ${done} after ${Math.round((now() - request.since) / 1000)} s`);
        return got;
      } finally {
        cancel(timer);
        if (slow.delete(request)) changed();
      }
    },
  };
}

/** An item's external ids as its copies are linked by them, as the server
 *  compares them (external_id, crates/sdk/src/items.rs): opaque text. */
const refsOf = (ids) => Object.entries(ids || {}).map(([s, v]) => [s.trim().toLowerCase(), String(v ?? '').trim()]).filter(([s, v]) => s && v).map((r) => r.join(':'));

/** Whether `kept` (`{ plugin, media_type, item_id, external_ids }`), kept on
 *  one copy of a title, is of `item`: any plugin's copy of it, or by an
 *  external id they share. `item` is a library row or a fill's context: its
 *  other copies are its `sources`. */
export function sameTitle(item, kept) {
  if (!item || !kept) return false;
  if (item.media_type && kept.media_type && item.media_type !== kept.media_type) return false;
  const copies = [{ plugin: item.plugin, item_id: item.item_id ?? item.id }, ...(Array.isArray(item.sources) ? item.sources : [])];
  if (copies.some((c) => c.plugin === kept.plugin && c.item_id === kept.item_id)) return true;
  const ids = refsOf(item.external_ids);
  return refsOf(kept.external_ids).some((r) => ids.includes(r));
}

/** The helpers every plugin screen gets on its host API (`palantarr.<name>`),
 *  in the app and in a frame alike. */
export const HOST_HELPERS = Object.freeze({
  el, held, bytes, fieldText, picture, itemRow, typeColour, localDay, svgEl, permissionLabel, installLabel,
  injectStyle, viewerLoading, failed, readWithProgress, fetchWithProgress, fetchStart, progressSaver, savedProgress, readAll,
  queryTerms, termText, typedTerms, suggest, copyText, watcher, sameTitle,
});
