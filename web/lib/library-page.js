// The merged library, a page at a time, as the server cuts it
// (crates/server/src/library_page.rs), for the demo, which has no server.
// Both are held to one corpus of cases
// (crates/server/tests/library_page_cases.json): the server's is the
// reference, and a difference here is a bug here.

import { queryTerms, sameTitle } from './el.js';

const PAGE_DEFAULT = 100;
const PAGE_MAX = 500;
const FACET_VALUES = 40;
const NONE = '';

/** Compares strings by code point, as Rust's `str` ordering does. */
function byCodePoint(a, b) {
  const x = Array.from(a);
  const y = Array.from(b);
  for (let i = 0; i < Math.min(x.length, y.length); i++) {
    const d = x[i].codePointAt(0) - y[i].codePointAt(0);
    if (d) return d;
  }
  return x.length - y.length;
}

/** The number in a string as Rust's `f64` parse reads it, or null: a finite
 * one ("Infinity" is a title). */
function asNumber(s) {
  if (!/^[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?$/.test(s)) return null;
  const n = Number(s);
  return Number.isFinite(n) ? n : null;
}

/** Numbers as numbers, and first; the rest as text ignoring case; no value
 * last. */
function compare(a, b) {
  if (a == null && b == null) return 0;
  if (a == null) return 1;
  if (b == null) return -1;
  const x = asNumber(a);
  const y = asNumber(b);
  if (x !== null && y !== null) return x - y;
  if (x !== null || y !== null) return x !== null ? -1 : 1;
  return byCodePoint(a.toLowerCase(), b.toLowerCase());
}

/** A field value as text: strings as they are, the rest as JSON writes them. */
const text = (v) => (v == null ? '' : typeof v === 'string' ? v : JSON.stringify(v));

/** A field's values on an item, as text. */
function values(i, f) {
  if (f === 'title') return [i.title];
  if (f === 'media_type') return [i.media_type];
  if (f === 'plugin') return [i.plugin];
  if (f === 'available') return [i.available ? 'yes' : 'no'];
  const v = (i.fields || {})[f];
  if (v == null) return [];
  return (Array.isArray(v) ? v.map(text) : [text(v)]).filter((s) => s !== '');
}

/** Every plugin that owns or contributed to an item. */
function itemPlugins(i) {
  const sources = (i.sources || []).map((s) => s.plugin);
  if (!sources.length) return [i.plugin];
  const out = [];
  for (const p of [...sources, i.plugin]) if (!out.includes(p)) out.push(p);
  return out;
}

const count = (o, k) => { o[k] = (o[k] || 0) + 1; };
const caseless = (a, b) => a.toLowerCase() === b.toLowerCase();

/** An unsigned whole number, as Rust's `usize` parse reads it, or null. */
const whole = (v) => (v != null && /^\+?\d+$/.test(String(v)) ? Number(String(v).replace('+', '')) : null);

/** Whether `key` (`<plugin>:<media_type>:<id>`, the id whatever follows
 *  the second colon) names item `i`. */
function isKey(i, key) {
  const [plugin, type, ...id] = key.split(':');
  return id.length > 0 && plugin === i.plugin && type === i.media_type && id.join(':') === i.id;
}

/** Whether item `i`'s title, subtitle, an alias, overview or one of the
 *  `searched` fields' values has `needle` (lowercased). */
function finds(i, needle, searched) {
  const has = (s) => s != null && String(s).toLowerCase().includes(needle);
  return has(i.title) || has(i.subtitle) || (i.aliases || []).some((a) => has(a.title))
    || has(i.overview) || searched.some((f) => values(i, f).some(has));
}

/** `q`'s words searched for (lowercased, or null) and its terms, each
 *  [field, value] (lib/el.js `queryTerms`, the search box's reading too). */
function asked(q, fields) {
  const { terms, words } = queryTerms(q, fields);
  const plain = words.join(' ');
  return { needle: plain ? plain.toLowerCase() : null, terms: terms.map((t) => [t.field, t.value]) };
}

/** `date` as a time to compare by; none, or not a date, null. */
const time = (date) => (date && !Number.isNaN(Date.parse(date)) ? Date.parse(date) : null);

/** Newest first, none last. */
const newest = (a, b) => (a === b ? 0 : a === null ? 1 : b === null ? -1 : b - a);

/** When an item came in: by its own word, else its newest file's import. */
function arrived(i) {
  const files = (i.files || []).map((f) => time(f.release && f.release.imported_at)).filter((t) => t !== null);
  return time(i.added_at) ?? (files.length ? Math.max(...files) : null);
}

/** Whether a place is past its start and not finished. */
const inProgress = (p) => !p.finished && (p.position != null ? p.position > 0 : !!(p.cursor || p.count || p.last_at));

/** The latest of `places` in item `i`, whichever of its copies it's in, or
 *  null; none dated, one finished. */
function placeIn(i, places) {
  const its = places.filter((p) => sameTitle(i, p));
  its.sort((a, b) => newest(time(a.last_at), time(b.last_at)) || !!b.finished - !!a.finished || inProgress(b) - inProgress(a));
  return its[0] || null;
}

/** Those of `items` on `shelf` (crates/server/src/shelves.rs), the latest
 *  first, with the place each is there by; every item, no shelf asked. */
function shelve(items, places, shelf) {
  if (!shelf) return items;
  const by = { in_progress: inProgress, finished: (p) => !!p.finished }[shelf];
  const on = shelf === 'added'
    ? items.map((item) => ({ item, at: arrived(item) })).filter((x) => x.at !== null)
    : items.map((item) => ({ item, place: placeIn(item, places) })).filter((x) => x.place && by && by(x.place))
      .map((x) => ({ at: time(x.place.last_at), item: { ...x.item, progress: { ...x.place, plugin: undefined, item_id: x.item.id, title: x.item.title } } }));
  return on.sort((a, b) => newest(a.at, b.at) || byTitle(a.item, b.item)).map((x) => x.item);
}

/** By title ignoring case, then plugin and id. */
const byTitle = (a, b) => byCodePoint(a.title.toLowerCase(), b.title.toLowerCase())
  || byCodePoint(a.plugin, b.plugin) || byCodePoint(a.id, b.id);

/** The page `q` (the query string's values) asks for, from `lib`'s items, fields and
 *  the user's `places`. */
export function libraryPage(lib, q) {
  const some = (k) => { const v = q[k] == null ? '' : String(q[k]).trim(); return v || null; };
  const list = (k) => String(q[k] || '').split(',').map((x) => x.trim()).filter(Boolean);
  const key = some('key');
  const types = list('media_types');
  if (!types.length && key && key.split(':')[1]) types.push(key.split(':')[1]);
  const plugins = list('plugins');
  const have = { yes: true, no: false }[some('have')];
  const filters = Object.entries(q).filter(([k, v]) => k.startsWith('filter.') && v != null && String(v).trim() !== '').map(([k, v]) => [k.slice(7), String(v).trim()]);
  const sort = some('sort') || 'title';
  const group = some('group');
  const descending = q.dir === 'desc';
  const limit = Math.min(Math.max(whole(q.limit) ?? PAGE_DEFAULT, 1), PAGE_MAX);
  const offset = whole(q.offset) ?? 0;

  const textAndHave = (i) => (needle == null || finds(i, needle, searched))
    && (have === undefined || !!i.available === have);
  const keyed = (i) => key == null || isKey(i, key);
  const matchesPlugins = (i) => !plugins.length || itemPlugins(i).some((p) => plugins.includes(p));
  const fieldFilters = (i, except) => terms.every(([f, want]) => f === except || values(i, f).some((v) => caseless(v, want)));
  const inScope = (i) => (!types.length || types.includes(i.media_type)) && matchesPlugins(i);

  const shelf = some('shelf');
  const items = shelve(lib.items || [], lib.places || [], shelf);
  const fields = lib.fields || [];
  const { needle, terms: termsInQ } = asked(some('q'), fields);
  const terms = [...filters, ...termsInQ];
  const searched = fields.filter((f) => ['text', 'tags'].includes(f.kind)).map((f) => f.id);
  const facets = { media_types: {}, plugins: {}, fields: {} };
  for (const i of items.filter((i) => keyed(i) && textAndHave(i) && fieldFilters(i))) {
    if (matchesPlugins(i)) count(facets.media_types, i.media_type);
    if (!types.length || types.includes(i.media_type)) for (const p of itemPlugins(i)) count(facets.plugins, p);
  }
  for (const f of fields.filter((f) => f.filter !== false && ['enum', 'tags', 'text'].includes(f.kind))) {
    const counts = {};
    for (const i of items.filter((i) => keyed(i) && textAndHave(i) && fieldFilters(i, f.id) && inScope(i))) for (const v of values(i, f.id)) count(counts, v);
    const n = Object.keys(counts).length;
    if (n > 1 && (f.kind !== 'text' || n <= FACET_VALUES)) facets.fields[f.id] = counts;
  }

  const shown = items.filter((i) => keyed(i) && textAndHave(i) && fieldFilters(i) && inScope(i));
  const rows = group
    ? shown.flatMap((item) => { const g = values(item, group); return (g.length ? g : [NONE]).map((grp) => ({ group: grp, ...item })); })
    : shown.map((item) => ({ ...item }));
  rows.sort((a, b) => {
    let byGroup = 0;
    if (group && a.group !== b.group) byGroup = a.group === NONE ? 1 : b.group === NONE ? -1 : compare(a.group, b.group);
    if (shelf && !some('sort')) return byGroup;
    let within = compare(values(a, sort)[0], values(b, sort)[0]);
    if (descending) within = -within;
    return byGroup || within || byTitle(a, b);
  });
  return { fields, rows: rows.slice(offset, offset + limit), total: rows.length, offset, limit, facets, failures: lib.failures || [] };
}
