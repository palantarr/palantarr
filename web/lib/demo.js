// The demo's server: what answers lib/api.js on a static host, from the
// fixtures under assets/demo/. What a visitor changes is theirs for the
// visit: it's changed in the fixture as this tab has it, kept in the tab's
// session storage and nowhere else. Files they open are built when the site
// is (.github/scripts/demo-media.mjs), under assets/demo/media/. What
// neither answers needs a server, and says so.
//
// One table of routes answers it all: the server's own calls here, and the
// demo's plugins' in assets/demo/stand-ins/, which is data like the
// fixtures: nothing here knows a plugin.

import { libraryPage } from './library-page.js';
import { mergeSettings } from './my-settings.js';

const FILES = new URL('../assets/demo/', import.meta.url);
const KEPT = 'palantarr-demo.';

const needsServer = () => new Error('not in the demo: it needs a server');

// --- The visit ---

const changed = new Map(); // fixtures as this visit has them, by name, as JSON
let full = false;
let index = null; // what was built, asked for once

/** Fixture `name` as this visit changed it, or null. */
function own(name) {
  if (!changed.has(name)) {
    let text = null;
    try { text = sessionStorage.getItem(KEPT + name); } catch { /* told: storage blocked, so kept in memory only */ }
    if (text === null) return null;
    changed.set(name, text);
  }
  return JSON.parse(changed.get(name));
}

function keep(name, value) {
  const text = JSON.stringify(value);
  changed.set(name, text);
  try {
    sessionStorage.setItem(KEPT + name, text);
  } catch (err) {
    if (!full) console.warn("The demo: this tab's storage is full or blocked, so changes last until the page is loaded again", err);
    full = true;
  }
}

/** Reads the tab's visit anew, as a page just opened does. */
export function reopen() {
  changed.clear();
  full = false;
  index = null;
}

/** Forgets the visit. */
export function forget() {
  reopen();
  try {
    const names = Array.from({ length: sessionStorage.length }, (_, n) => sessionStorage.key(n));
    for (const name of names.filter((n) => n && n.startsWith(KEPT))) sessionStorage.removeItem(name);
  } catch { /* told: storage blocked, so nothing kept */ }
}

// --- Fixtures ---

/** `/calendar` is calendar.json, `/media-types` media-types.json. */
const fixtureName = (path) => path.replace(/^\/+|\/+$/g, '').replace(/\//g, '-') || 'index';

/** Fixture `path` whole, as this visit has it; without one, `none` if given. */
async function whole(path, none) {
  const name = fixtureName(path);
  const mine = own(name);
  if (mine !== null) return mine;
  if (none !== undefined) return structuredClone(none);
  const res = await fetch(new URL(`${encodeURIComponent(name)}.json`, FILES));
  if (!res.ok) throw needsServer();
  return res.json();
}

let turn = Promise.resolve();
/** Changes fixture `path` for the visit: `edit` changes it in place, and
 *  what it answers is answered. One at a time, so none is lost. */
function change(path, edit, none) {
  const done = turn.then(async () => {
    const doc = await whole(path, none);
    const answer = await edit(doc._anchor ? doc.data : doc);
    keep(fixtureName(path), doc);
    return answer;
  });
  turn = Promise.allSettled([done]); // a failure is the caller's to say: the next goes on
  return done;
}

// Fixtures with dates carry `_anchor`, the day they were recorded on; every
// `at`, `…_at`, `start` and `end` in them is moved by however many days have passed
// since, so the demo's "upcoming" stays upcoming however old the fixture is.
const DAY = 86400000;
function shiftDates(value, days) {
  if (Array.isArray(value)) return value.map((v) => shiftDates(v, days));
  if (!value || typeof value !== 'object') return value;
  const out = {};
  for (const [k, v] of Object.entries(value)) {
    if (/^(at|start|end|\w+_at)$/.test(k) && typeof v === 'string') {
      const d = new Date(v);
      if (Number.isNaN(d.getTime())) { out[k] = v; continue; }
      const moved = new Date(d.getTime() + days * DAY).toISOString();
      out[k] = v.length === 10 ? moved.slice(0, 10) : moved.replace('.000Z', 'Z');
    } else {
      out[k] = shiftDates(v, days);
    }
  }
  return out;
}

// A `start`/`end` query narrows any `entries` list to items dated within it,
// as the server would.
function inRange(data, query) {
  if (!query || !data || !Array.isArray(data.entries) || (!query.start && !query.end)) return data;
  const day = (e) => String(e.at || '').slice(0, 10);
  return {
    ...data,
    ...(query.start ? { start: query.start } : {}),
    ...(query.end ? { end: query.end } : {}),
    entries: data.entries.filter((e) => (!query.start || day(e) >= query.start) && (!query.end || day(e) <= query.end)),
  };
}

// A `media_types` query (comma-separated) narrows `items`/`results`/`entries` to those types, and `q` the
// results to titles and subtitles containing it, as the plugins would.
function narrowed(data, query) {
  if (!query || !data || Array.isArray(data)) return data;
  // (Only entries with a media type: a list fill's lines have none.)
  const types = query.media_types ? String(query.media_types).split(',') : [];
  const wanted = (i) => (!types.length || !('media_type' in i) || types.includes(i.media_type))
    && (!query.q || `${i.title} ${i.subtitle || ''}`.toLowerCase().includes(String(query.q).toLowerCase()));
  const out = { ...data };
  for (const k of ['items', 'results', 'entries']) if (Array.isArray(data[k])) out[k] = data[k].filter(wanted);
  return out;
}

/** What a `GET` of `path` answers, from its fixture. */
async function read(path, query, none) {
  let data = await whole(path, none);
  // A fixture answering per query value: `_by` names the parameter, and
  // each value has its answer (`_default` for the rest).
  if (data && data._by) data = (query && data[query[data._by]]) || data._default || {};
  if (data && data._anchor) {
    const anchor = Date.parse(data._anchor + 'T00:00:00Z');
    const today = Date.parse(new Date().toISOString().slice(0, 10) + 'T00:00:00Z');
    data = shiftDates(data.data, Math.round((today - anchor) / DAY));
  }
  return narrowed(inRange(data, query), query);
}

// --- Built media ---

/** `{ items, ui }`: the files built for the demo's items, by
 *  `<plugin>:<media type>:<id>`, and for its screens. A site served without
 *  them has none. */
function media() {
  index ??= fetch(new URL('media/index.json', FILES)).then(async (res) => {
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    return res.json();
  }).catch((err) => {
    console.warn('The demo: no media was built for this site, so nothing opens (.github/scripts/demo-media.mjs)', err);
    return { items: {}, ui: [] };
  });
  return index;
}

const itemKey = (plugin, type, id) => `${plugin}:${type}:${id}`;

/** `items` with what opens those that have files, and whose they are. */
async function withMedia(items) {
  const built = (await media()).items;
  return items.map((i) => {
    const its = built[itemKey(i.plugin, i.media_type, i.id)];
    if (!its) return i;
    return {
      ...i,
      asset_types: its.asset_types || [...new Set(its.assets.map((a) => a.content_type))],
      overview: [i.overview, its.note].filter(Boolean).join(' '),
    };
  });
}

/** Where a plugin's UI file is: built, or the demo's copy. */
export async function uiFile(plugin, path) {
  const { ui } = await media();
  return new URL(`${ui.includes(`${plugin}/${path}`) ? 'media/' : ''}ui/${encodeURIComponent(plugin)}/${path.split('/').map(encodeURIComponent).join('/')}`, FILES);
}

async function assetsOf({ plugin, type, id }) {
  const its = (await media()).items[itemKey(plugin, type, id)];
  if (!its) throw needsServer();
  return its.assets;
}

// --- The server's own calls ---

/** Whether two items share an external id, as their copies are merged. */
const same = (a, b) => a.media_type === b.media_type
  && Object.entries(a.external_ids || {}).some(([scheme, id]) => (b.external_ids || {})[scheme] === id);
const caseless = (a, b) => a.toLowerCase() === b.toLowerCase();

/** Puts `tag` on `item`, or takes it off, wherever the demo has it. */
async function tagged(tag, item, on) {
  if (!Object.keys(item.external_ids || {}).length) throw new Error("an item without external ids can't be tagged");
  const put = (items) => {
    for (const i of items.filter((i) => same(i, item))) {
      const others = (i.fields?.tag || []).filter((t) => !caseless(t, tag));
      i.fields = { ...i.fields, tag: on ? [...others, tag] : others };
    }
    return items.flatMap((i) => i.fields?.tag || []);
  };
  await change('/search', (d) => { put(d.results); });
  const used = await change('/library', (d) => put(d.items));
  await change('/tags', (d) => {
    const others = d.tags.filter((t) => !caseless(t, tag));
    d.tags = (used.some((t) => caseless(t, tag)) ? [...others, tag] : others).sort((a, b) => a.localeCompare(b));
  });
  return null;
}

const isPlace = ({ plugin, type, id }) => (p) => p.plugin === plugin && p.media_type === type && p.item_id === id;

/** A plugin's `POST` answered from the calls recorded for it
 *  (.github/scripts/demo-files.mjs): `{calls: [{body, answer}]}`, matched by
 *  body, less the dotted fields `_ignore` names. */
async function recorded(path, body) {
  const { calls = [], _ignore: ignored = [] } = await whole(path);
  const canon = (v, at) =>
    Array.isArray(v)
      ? v.map((x) => canon(x, at))
      : v && typeof v === 'object'
        ? Object.fromEntries(Object.keys(v).sort()
          .filter((k) => v[k] != null && !ignored.includes(at + k))
          .map((k) => [k, canon(v[k], `${at}${k}.`)]))
        : v;
  const shape = (b) => JSON.stringify(canon(b || {}, ''));
  const call = calls.find((c) => shape(c.body) === shape(body));
  if (!call) throw needsServer();
  return call.answer;
}

const ROUTES = {
  'GET /library/page': async ({ query }) => {
    const library = await read('/library', {});
    return libraryPage({ ...library, items: await withMedia(library.items) }, query || {});
  },
  'GET /search': async ({ query }) => {
    const found = await read('/search', query);
    return { ...found, results: await withMedia(found.results) };
  },
  'PATCH /settings': ({ body }) => change('/settings', (settings) => {
    const merged = mergeSettings(settings, body);
    for (const k of Object.keys(settings)) delete settings[k];
    return Object.assign(settings, merged);
  }),
  'PUT /tags/:tag': ({ tag, body }) => tagged(tag, body, true),
  'DELETE /tags/:tag': ({ tag, body }) => tagged(tag, body, false),
  'GET /progress/:plugin/:type/:id': async (at) =>
    ({ items: ((await read('/library', {})).places || []).filter(isPlace(at)), failures: [] }),
  'PUT /progress/:plugin/:type/:id': (at) => change('/library', (d) => {
    const before = (d.places || []).find(isPlace(at));
    const { finished = false, position, cursor } = at.body || {};
    const place = { plugin: at.plugin, item_id: at.id, media_type: at.type, title: '', finished, position, cursor, count: before?.count || 1, last_at: new Date().toISOString() };
    d.places = [place, ...(d.places || []).filter((p) => p !== before)];
    return { updated: [at.plugin], failures: [] };
  }),
  'GET /downloads/:plugin/:type/:id/assets': async (at) => ({ assets: (await assetsOf(at)).map(({ file: _, ...asset }) => asset) }),
  'POST /downloads/:plugin/:type/:id/grant/*asset': async (at) => {
    const asset = (await assetsOf(at)).find((a) => a.id === at.asset);
    if (!asset) throw needsServer();
    return { url: new URL(`media/${asset.file}`, FILES).href, expires_in: 3600 };
  },
  'GET /viewers/:plugin/:viewer/available': () => read('/viewers/available'),
  // Its item's recording, whichever viewer it's of; without one, refused as
  // when a machine is full.
  'POST /viewers/:plugin/:viewer/sessions': async ({ body: { item } }) => {
    const { recording } = (await media()).items[itemKey(item?.plugin, item?.media_type, item?.item_id)] || {};
    if (!recording) return read('/viewers/session');
    return { state: 'recorded', url: new URL(`media/${recording.file}`, FILES).href, needs: recording.needs };
  },
  'POST /sync/now': () => read('/sync/status'),
  'POST /client-error': () => null, // no server's log to add to: the console has it
  'POST /plugins/:plugin/app/*rest': ({ path, body }) => recorded(path, body),
};

/** `routes` as `[method, pattern, answer]`: `:name` is one segment, `*name`
 *  the rest. */
const compiled = (routes) => Object.entries(routes).map(([route, answer]) => {
  const [method, path] = route.split(' ');
  const pattern = path.replace(/[.]/g, '\\.').replace(/:(\w+)/g, '(?<$1>[^/]+)').replace(/\*(\w+)/g, '(?<$1>.+)');
  return [method, new RegExp(`^${pattern}$`), answer];
});

let table = null;
/** The demo's plugins' routes, before the server's. */
const routes = async () => {
  table ??= import('../assets/demo/stand-ins/index.js').then((m) => [...compiled(m.routes), ...compiled(ROUTES)]);
  return table;
};

/** What a stand-in reads and changes the visit's fixtures by. */
const stand = { read, change };

/** Answers `method` of `path` (under /api/v1) as the server would. */
export async function answer(method, path, { query, body } = {}) {
  const [at] = path.split('?');
  for (const [m, pattern, reply] of await routes()) {
    const found = m === method && at.match(pattern);
    if (!found) continue;
    const named = Object.fromEntries(Object.entries(found.groups || {}).map(([k, v]) => [k, decodeURIComponent(v)]));
    return reply({ ...named, path: at, query: query || {}, body }, stand);
  }
  if (method !== 'GET') throw needsServer();
  return read(at, query);
}
