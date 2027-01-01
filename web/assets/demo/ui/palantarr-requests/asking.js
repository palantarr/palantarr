// What asking for an item takes, shared by the requests plugin's screens
// (each loads it with `palantarr.module('asking.js')`): how a request's
// status reads, what there is to ask for, what may be asked for, what the
// user asked for already, asking, for all of it or parts, and following how
// that goes while a screen is open; and following a tag's modes.

const LABELS = {
  waiting: ['Waiting for approval', ''],
  requested: ['Requested', ''],
  approved: ['On its way', 'warn'],
  downloading: ['Downloading', ''],
  partially_available: ['Partially available', 'warn'],
  available: ['Available', 'ok'],
  declined: ['Declined', 'warn'],
  failed: ['Failed', 'warn'],
  open: ['Open', 'warn'],
  resolved: ['Resolved', 'ok'],
  dismissed: ['Dismissed', ''],
};

/** A status in words. */
export const label = (status) => (LABELS[status] || [status, ''])[0];

/** A status as a tag (`el`, the host API's helper), with a download's
 *  progress, and `of` what it is (`Season 1`), if given. */
export function tag(el, status, progress, of = '') {
  const [base, tone] = LABELS[status] || [status, ''];
  const text = status === 'downloading' && typeof progress === 'number' && !Number.isNaN(progress)
    ? `${base} ${Math.round(progress)}%`
    : base;
  return el('span', { class: 'tag' + (tone ? ' ' + tone : ''), text: of ? `${of}: ${text}` : text });
}

/** The most parts a request names before counting the rest. */
const PARTS_NAMED = 3;

/** The parts request `r` is for, in words; '' for all of its title. */
export function partsText(r) {
  const names = r.part_names && r.part_names.length ? r.part_names : r.parts || [];
  const more = names.length - PARTS_NAMED;
  return names.slice(0, PARTS_NAMED).join('; ') + (more > 0 ? ` and ${more} more` : '');
}

/** A media type's name as it reads mid-sentence: `Movies` lower-cased,
 *  `TV Shows` as `TV shows`. */
export const inSentence = (name) => String(name).split(' ')
  .map((w) => (/^[A-Z][a-z]/.test(w) ? w[0].toLowerCase() + w.slice(1) : w)).join(' ');

/** "Search movies, TV shows, and games", from the media types there are to
 *  ask for. */
export function searchLine(types) {
  const names = types.map((t) => inSentence(t.name || t.id));
  return `Search ${new Intl.ListFormat('en', { type: 'conjunction' }).format(names)}`;
}

// What the buttons need, shared by every screen on a page and kept briefly:
// which plugins take requests, the user's requests, and their follows.
let known = null;

/** `{ takers, mine, follows, tags }`, each a promise, fetched when first
 *  asked for and kept a few seconds (`follows`, the items followed, and
 *  `tags`, the tags, are one read); read through the host's readAll, so
 *  one that failed is said (`forget` before its Retry, to ask again). */
export function knownFor(host) {
  if (!known || Date.now() - known.at > 5000) known = { at: Date.now(), reads: {} };
  const { reads } = known;
  const once = (path) => reads[path] || (reads[path] = host.call('GET', path));
  return {
    get takers() { return once('takers'); },
    get mine() { return once('mine'); },
    get follows() { return once('follows').then((f) => f.follows || []); },
    get tags() { return once('follows').then((f) => f.tags || []); },
  };
}

/** Fetched again next time: something was asked, withdrawn or followed. */
export const forget = () => { known = null; };

/** Fetched again next time unless it was just now: every screen on a page
 *  refreshing at once shares one read. */
export const refreshed = () => { if (known && Date.now() - known.at > 1000) known = null; };

// --- While a screen is open ---

const MOVING = ['requested', 'approved', 'downloading', 'partially_available'];
const NEWS = /^(request|download|media)\./;
const NEWS_SETTLES_MS = 500;
const CHECK_MS = 20000;

/** Whether any of `requests` is on its way, so its status changes with no
 *  one here doing anything. */
export const moving = (requests) => requests.some((r) => MOVING.includes(r.status));

/** Calls `refresh` when the app hears news of a request, a download or
 *  media, and now and then while `underway()` and the page is seen; one at
 *  a time. Returns what stops it. */
export function follow(refresh, underway) {
  let due = null;
  let running = false;
  let again = false;
  const run = async () => {
    if (running) { again = true; return; }
    running = true;
    try {
      do { again = false; await refresh(); } while (again);
    } finally {
      running = false;
    }
  };
  const news = (e) => {
    if (!NEWS.test(String(e.detail && e.detail.kind))) return;
    clearTimeout(due);
    due = setTimeout(run, NEWS_SETTLES_MS);
  };
  const timer = setInterval(() => { if (!document.hidden && underway()) run(); }, CHECK_MS);
  window.addEventListener('palantarr:event', news);
  return () => {
    again = false;
    clearTimeout(due);
    clearInterval(timer);
    window.removeEventListener('palantarr:event', news);
  };
}

// --- Following a tag ---

const MODE_WORDS = {
  notify: 'Notify me',
  request: 'Add to my requests',
  show: 'Just show me',
};

/** What a tag follow does with a new title, in the order offered: tell the
 *  user, ask for it, or only show it (Discover, the calendar). */
export const MODES = Object.keys(MODE_WORDS);

/** A tag follow's mode in words. */
export const modeWords = (mode) => MODE_WORDS[mode] || mode;

/** The tag follow of `{ prefix, value }` among `tags`, if any: prefix and
 *  value each matched ignoring case. */
export function tagFollowed(tags, { prefix, value }) {
  const same = (a, b) => String(a).toLowerCase() === String(b).toLowerCase();
  return tags.find((t) => same(t.prefix, prefix) && same(t.value, value));
}

/** A tag as it reads: `director: Ada Vance`. */
export const tagText = ({ prefix, value }) => `${prefix}: ${value}`;

/** Whether `item` may be asked for: not in the library, and its plugin
 *  takes requests for its type (`takers`, the `takers` route's answer). */
export function takes(takers, item) {
  const taker = takers[item.plugin];
  return !item.in_library && !!taker && (taker.media_types || []).includes(item.media_type);
}

/** Whether `item`'s plugin takes requests for parts of it, in the library
 *  or not: it may be there in part. */
export const takesParts = (takers, item) => ((takers[item.plugin] || {}).parts || []).includes(item.media_type);

/** Those of `kept` (requests, follows) that are of `item`'s title, whichever
 *  plugin's copy of it each was made for. */
export const ofTitle = (host, kept, item) => kept.filter((k) => host.sameTitle(item, k));

/** `item`, a title, as the copy to act on: the one shown if its plugin takes
 *  requests, else another copy whose plugin does. */
export function copyTaken(takers, item) {
  const taken = (c) => (((takers[c.plugin] || {}).media_types) || []).includes(item.media_type);
  const copy = taken(item) ? item : (item.sources || []).find(taken);
  return copy ? { ...item, plugin: copy.plugin, item_id: copy.item_id } : item;
}

const standing = (mine, variant) => mine.filter((r) => (r.variant || null) === (variant || null) && r.status !== 'declined' && r.status !== 'failed');
const forParts = (r) => !!(r.parts && r.parts.length);

/** The user's request standing (for `variant`) among `mine`, those of one
 *  title (`ofTitle`), if any: not declined or failed, which may be asked again. For all of it, or
 *  for any of `parts` (a part's id and those of what it's in). */
export function asked(mine, variant, parts = []) {
  return standing(mine, variant).find((r) => !forParts(r) || parts.some((p) => r.parts.includes(p)));
}

/** The user's requests among `mine`, those of one title, standing for parts
 *  of it, each as a tag. */
export const partTags = (el, mine, variant) => standing(mine, variant).filter(forParts)
  .map((r) => tag(el, r.status, r.progress, partsText(r)));

/** Picks parts of `item` and asks for them: every part there is, those held
 *  or asked for already (among `mine`, those of the title) marked and not offered. `done` with
 *  the request made; `close` when it's put away. */
export function partsPicker(host, item, { mine, variant = null, onBehalfOf = '', done, close }) {
  const { el } = host;
  const title = item.title || item.item_id;
  const box = el('div', { class: 'basis-full', role: 'group', 'aria-label': `Parts of ${title}` });
  const away = () => el('button', { type: 'button', class: 'btn btn-xs', text: 'Cancel', onclick: close });
  const load = async () => {
    box.replaceChildren(el('div', { class: 'muted text-sm', text: `Loading the parts of ${title}…` }));
    const { plugin, media_type, item_id } = item;
    try {
      const { parts } = await host.call('GET', 'parts', { query: { plugin, media_type, item_id } });
      show(parts || []);
    } catch (e) {
      box.replaceChildren(host.failed(`Couldn't load the parts of ${title}`, e, load), away());
    }
  };
  const show = (parts) => {
    const picked = new Set();
    const rows = [];
    let sending = false;
    const send = el('button', {
      type: 'button',
      class: 'btn btn-xs btn-primary',
      onclick: async () => {
        sending = true;
        update();
        const r = await ask(host, item, { variant, onBehalfOf, parts: [...picked] });
        sending = false;
        if (r) done(r);
        else update();
      },
    });
    const update = () => {
      for (const { id, within, input, held } of rows) {
        const inPicked = within.some((w) => picked.has(w));
        if (inPicked) picked.delete(id);
        input.checked = held || inPicked || picked.has(id);
        input.disabled = held || inPicked || sending;
      }
      send.disabled = sending || !picked.size;
      send.textContent = sending ? 'Requesting…' : `Request ${picked.size || ''} ${picked.size === 1 ? 'part' : 'parts'}`.replace(/ +/, ' ');
    };
    const list = (some, within) => el('div', { class: 'rows' }, some.flatMap((p) => {
      const had = !p.available && asked(mine, variant, [p.id, ...within]);
      const input = el('input', {
        type: 'checkbox',
        onchange: () => {
          if (input.checked) picked.add(p.id);
          else picked.delete(p.id);
          update();
        },
      });
      rows.push({ id: p.id, within, input, held: !!p.available || !!had });
      const inner = p.parts || [];
      return [
        el('label', { class: 'row static tight' }, [
          input,
          el('span', { class: 'row-title text-sm', text: p.label || p.id }),
          el('span', { class: 'row-meta' }, [
            p.available ? el('span', { class: 'tag ok', text: 'In library' }) : null,
            had ? tag(el, had.status, had.progress) : null,
          ]),
        ]),
        inner.length ? el('details', { class: 'ml-22' }, [
          el('summary', { class: 'muted text-xs', text: `${inner.length} in ${p.label || p.id}` }),
          list(inner, [p.id, ...within]),
        ]) : null,
      ];
    }));
    box.replaceChildren(
      parts.length ? list(parts, []) : el('div', { class: 'muted text-sm', text: `${title} has no parts to choose from.` }),
      el('div', { class: 'flex gap-6 mt-8' }, [parts.length ? send : null, away()]),
    );
    update();
  };
  load();
  return box;
}

/** Asks for `item` (`{ plugin, media_type, item_id, title, image, external_ids,
 *  fields }`), or `parts` of it, in `variant`, for `onBehalfOf` if given: the request
 *  kept, or null when refused (said in a toast). */
export async function ask(host, item, { variant = null, onBehalfOf = '', parts = [] } = {}) {
  const forUser = onBehalfOf.trim();
  const body = {
    plugin: item.plugin,
    media_type: item.media_type,
    item_id: item.item_id,
    title: item.title || item.item_id,
    image: item.image || null,
    ...(item.external_ids ? { external_ids: item.external_ids } : {}),
    ...(variant ? { variant } : {}),
    ...(parts.length ? { parts } : {}),
    ...(forUser ? { on_behalf_of: forUser } : {}),
    ...(item.fields ? { fields: item.fields } : {}),
  };
  try {
    const r = await host.call('POST', 'requests', { body });
    host.toast(`${body.title}: ${label(r.status)}`);
    forget();
    return r;
  } catch (e) {
    console.error('Not requested:', e);
    host.toast(`Not requested: ${e.message}`, true);
    return null;
  }
}
