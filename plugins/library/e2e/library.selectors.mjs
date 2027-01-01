// What the Library's screen is checked by: its own markup (plugins/library/ui/library.js).

/** The screen's element, in the page or its frame. */
export const SCREEN = 'palantarr-library';
/** The search box: a title's words, and `<prefix>:<value>` terms. */
export const TITLE_FILTER = 'input[aria-label="Filter by title or tag"]';
/** Each item as a cover. */
export const COVER = 'button.cover';
/** Each item in a list. */
export const ROW = 'button.lib-row';
/** The button adding the next page. */
export const SHOW_MORE = /^Show more/;
/** Where the server answers a page of the merged library. */
export const PAGE_API = '**/api/v1/library/page?*';
/** Where the server answers the available media types. */
export const MEDIA_TYPES_API = '**/api/v1/media-types';
/** Where the server answers what plugins put in the app, and whose run in it. */
export const CONTRIBUTIONS_API = '**/api/v1/contributions';
/** Where the server answers the merged calendar. */
export const CALENDAR_API = '**/api/v1/calendar?*';
/** The two-way Library / Coming up switch on a media type's page. */
export const MODE_SWITCH = '[role="group"][aria-label="Library or Coming up"]';

/** A shelf's row above the library, by its name. */
export const shelfRow = (screen, name) => screen.getByRole('region', { name, exact: true });
/** Home's Continue widget. */
export const CONTINUE = 'palantarr-library-continue';

/** A library page of `total` made-up items from `offset`, as the server
 *  answers one: each titled "Item <n>"; with `key`, that item alone; none
 *  on a shelf. */
export function fakePage(url, total = 150) {
  const q = new URL(url).searchParams;
  const offset = Number(q.get('offset') || 0);
  const limit = Number(q.get('limit') || 100);
  const needle = (q.get('q') || '').trim().toLowerCase();
  const key = q.get('key');
  const all = [];
  for (let n = 0; n < (q.get('shelf') ? 0 : total); n += 1) {
    const title = `Item ${String(n).padStart(3, '0')}`;
    const keyed = !key || key === `e2e-shelf:e2e-zine:z${n}`;
    if (keyed && (!needle || title.toLowerCase().includes(needle))) {
      all.push({ plugin: 'e2e-shelf', media_type: 'e2e-zine', id: `z${n}`, title, available: true, fields: {} });
    }
  }
  const rows = all.slice(offset, offset + limit);
  return { fields: [], rows, total: all.length, offset, limit, facets: { media_types: { 'e2e-zine': all.length }, plugins: { 'e2e-shelf': all.length }, fields: {} }, failures: [] };
}

/** `fakePage`, with two items in progress, a quarter of the way in, and the
 *  other shelves empty. */
export function shelvedPage(url) {
  if (new URL(url).searchParams.get('shelf') !== 'in_progress') return fakePage(url);
  const page = fakePage(url.replace(/shelf=[^&]*/, ''), 2);
  return { ...page, rows: page.rows.map((r) => ({ ...r, progress: { position: 0.25, finished: false } })) };
}

/** Where the server answers the user's own tags, and takes one on or off an item. */
export const TAGS_API = '**/api/v1/tags';
export const TAG_API = '**/api/v1/tags/*';
/** The search box's suggestions. */
export const SUGGESTIONS = '[role="listbox"]';

/** Two media types sharing a tags field (`genre`), as the server lists them. */
export const TAGGED_TYPES = ['e2e-zine', 'e2e-tape'].map((id) => ({
  id,
  name: id === 'e2e-zine' ? 'Zines' : 'Tapes',
  plugins: ['e2e-shelf'],
  services: ['library'],
  fields: [{ id: 'genre', label: 'Genres', kind: 'tags', filter: true, sort: true, group: true }],
}));

const TAGGED = [
  { media_type: 'e2e-zine', id: 'z1', title: 'Night Zine', genre: ['Horror'] },
  { media_type: 'e2e-tape', id: 't1', title: 'Night Tape', genre: ['Horror'] },
  { media_type: 'e2e-zine', id: 'z2', title: 'Day Zine', genre: ['Comedy'] },
].map(({ genre, ...i }) => ({ plugin: 'e2e-shelf', available: true, external_ids: { e2eref: i.id }, fields: { genre }, ...i }));

/** A library page of the tagged items, as the server answers one: its `q`'s
 *  `genre:` terms (a value whole, ignoring case) and words (in the title),
 *  its `media_types`; facets counting genres. None on a shelf. */
export function fakeTaggedPage(url) {
  const q = new URL(url).searchParams;
  const types = (q.get('media_types') || '').split(',').filter(Boolean);
  const words = [];
  const genres = [];
  for (const [, prefix, quoted, bare] of (q.get('q') || '').matchAll(/(?:(\w+):)?(?:"([^"]*)"|(\S+))/g)) {
    if (prefix && prefix.toLowerCase() === 'genre') genres.push((quoted ?? bare).toLowerCase());
    else words.push(prefix ? `${prefix}:${quoted ?? bare}` : (quoted ?? bare));
  }
  const rows = TAGGED.filter((i) => !q.get('shelf') && (!types.length || types.includes(i.media_type))
    && genres.every((g) => i.fields.genre.some((v) => v.toLowerCase() === g))
    && words.every((w) => i.title.toLowerCase().includes(w.toLowerCase())));
  const count = (key) => rows.reduce((o, i) => { for (const k of [].concat(key(i))) o[k] = (o[k] || 0) + 1; return o; }, {});
  return {
    fields: [TAGGED_TYPES[0].fields[0], { id: 'tag', label: 'Tags', kind: 'tags', filter: true, sort: false, group: true }],
    rows, total: rows.length, offset: 0, limit: 100,
    facets: { media_types: count((i) => i.media_type), plugins: count((i) => i.plugin), fields: { genre: count((i) => i.fields.genre) } },
    failures: [],
  };
}
