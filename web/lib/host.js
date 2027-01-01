// The host API: what a plugin's screen (a view, or a component fill) may
// ask of the app. One object, versioned; a framed screen reaches it over
// postMessage (lib/frame.js), with the same names and arguments.
//
//   version                      the API's version
//   user                         { id, name }
//   branding                     { app_name, has_custom_logo, logo_url, logo_animation, default_theme }
//   context                      for a fill in an item.* slot: { plugin, media_type, item_id, title, image, in_library,
//                                external_ids, sources, variants, releases } (sources: the title's other copies,
//                                { plugin, item_id }; releases: those its files came from, by name); for a
//                                viewer, also the item's subtitle, overview, fields (as the plugin gave them) and parts;
//                                for a fill in a tag.* slot, the tag: { prefix, value } (`director`, `Ada Vance`)
//   params                       for a view: its route's other parameters, e.g. { open: '...' }
//   mediaType                    the one media type the screen is for (a view opened for a
//                                type, a fill for an item), or null. Every merged call
//                                below is then of that type only, whatever the screen asks:
//                                it has no way to reach another type's plugins
//   calendar(start, end, mediaType)  the merged calendar, of one media type if given
//   libraryPage(query)           the merged library, a page at a time, with counts
//                                (`key: '<plugin>:<type>:<id>'` for one item)
//   search(q, mediaType)         the merged search
//   mediaTypes()                 the media types offered
//   userTags()                   the signed-in user's own tags (`tag:`), each once: { tags }
//   pluginNames()                the live plugins' names, by id
//   call(method, path, options)  the plugin's own backend (/v1/app/...): { query, body }
//   toast(message, isError)
//   navigate(route)              an app route, e.g. '#plugins'
//   showEntry(entry)             a calendar entry, in the app's inspector
//   showItem(item)               an item (a library item or search result), in the app's inspector
//   openItem(item)               a library item in what opens it first (a reader, a player), which
//                                goes to where the user got to; nothing opening it, showItem
//   shelves(), saveShelves(list) the user's own shelves for the screen's media type (for every
//                                one, a screen for none): filters saved under a name, in their
//                                order (lib/shelves.js), and saved as `list` has them
//   showPlugin(id, {settings})   a live plugin's details and settings, in the app's inspector;
//                                with settings: true, its settings first (as after installing).
//                                Answers whether the plugin is registered
//   slot(id, context)            in the app only: a shell slot's fills, drawn, for `context` (an
//                                item.* slot's item, or a tag.* slot's { prefix, value }); an element
//                                to place. Framed screens have no slot(): they can't host other
//                                plugins' screens.
//   storage(name)                one value this browser keeps for the plugin and the signed-in
//                                user, { get, set, getJson, setJson } (lib/user-storage.js), in a
//                                frame too (as it was when the frame started, and as it sets it)
//   refresh()                    in the app only: re-fetches plugins, media types, contributions
//                                and Doctor health so the sidebar hydrates without a reload.
//   refreshStyles()              the shell.style fills' stylesheets, applied again (after the
//                                screen changed what one serves)
//   itemAssets(), assetGrantUrl(id), itemProgress(), saveItemProgress(update)
//                                in an item's context: its files, a login-free address for one,
//                                and the user's progress through it
//   injectStyle, viewerLoading, readWithProgress, fetchWithProgress, fetchStart,
//   progressSaver, savedProgress
//                                the viewer kit (lib/el.js), in a frame too
//   failed(message, error, retry)
//                                a screen's failure, logged, with its reason and a Retry
//                                (lib/el.js), in a frame too
//   readAll(reads, retry)        reads beside the screen's own, settled: { values, failed, notice },
//                                a failed one's fallback, logged, and named in a notice with a
//                                Retry (lib/el.js), in a frame too
//   el(tag, attrs, children)     an element: the app's helper (lib/el.js), in a frame too
//   held(handler)                a click's or submit's handler, held while the promise it returned is
//                                unsettled: two presses, one change. el holds its own (lib/el.js),
//                                in a frame too
//   watcher(options)             watches what a screen waits for: one that takes past ten seconds
//                                is logged, and told to its onChange (lib/el.js), in a frame too
//   bytes(n)                     a byte size as the server writes one (lib/el.js), in a frame too
//   fieldText(field, value)      a field's value as text, by its kind (lib/el.js), in a frame too
//   picture(src, { of, instead, cover, ...attrs })
//                                art as an <img>, `instead()` where there's none or it doesn't load,
//                                which is logged as `of`'s; a `cover` whole in its place
//                                (lib/el.js), in a frame too
//   itemRow(item, { icon, meta, open, action })
//                                an item as a row of the app's (lib/el.js), in a frame too
//   typeColour(id)               a media type's colour, the same everywhere (lib/el.js), in a frame too
//   localDay(date)               a date's local day, YYYY-MM-DD (lib/el.js), in a frame too
//   svgEl(tag, attrs)            an SVG element (lib/el.js), in a frame too
//   sameTitle(item, kept)        whether what's kept on one copy of a title ({ plugin, media_type, item_id,
//                                external_ids }) is of `item` (the context, or a library item), whichever
//                                plugin's copy that is (lib/el.js), in a frame too
//   queryTerms(q, fields), termText(term), typedTerms(text, fields)
//                                the library's query terms (`genre:horror`), read and written as
//                                the server reads them (lib/el.js), in a frame too
//   suggest(input, options, pick)
//                                an input with suggestions as it's typed in, a combobox
//                                (lib/el.js), in a frame too
//   permissionLabel(permission)  a plugin permission, in words (lib/el.js), in a frame too
//   installLabel(kind)           how a plugin is installed, in words (lib/el.js), in a frame too
//   doctor                       whether the user is sent to the Doctor for what failed
//   unanswered(failures, name)   a merged view's failures as one notice (lib/el.js): who didn't
//                                answer, linking the Doctor when `doctor`, apart from who isn't
//                                set up yet (with its settings, when `doctor`); null for none.
//                                In a frame too
//   image(path)                  a plugin's image (/api/v1/plugins/<id>/images/...) as a Blob: its
//                                own plugin's, or one the host gave it (in a merged view's answer,
//                                or its context). A frame shows its
//                                images through it on its own: its requests go without the login,
//                                so an <img> pointing there is given a blob: URL
//   confirm(text)                the app's dialog, OK or Cancel: whether it was OK
//   prompt(text, value)          the app's dialog with an answer, starting as `value`: the answer,
//                                or null when cancelled
//   download(name, data, type)   `data` (text or a Blob) saved as the file `name`, of `type`
//                                (lib/dialogs.js): whether it was. A frame's sandbox has no
//                                dialogs or downloads; a framed screen's is asked of the user
//   module(path)                 another of the plugin's own UI modules (e.g. 'draw.js'),
//                                imported once; its exports. A frame imports it from
//                                moduleSource(path), the module's text.

import { api, apiOrigin, pluginImage } from './api.js';
import { askToSave, confirmDialog, promptDialog, saveFile } from './dialogs.js';
import { unanswered, toast, HOST_HELPERS } from './dom.js';
import { pluginImagePath } from './el.js';
import { usable } from './media-address.js';
import { userStorage } from './user-storage.js';

// A plugin's own modules, imported once each: 'plugin/path' -> Promise.
const modules = new Map();
const MODULE_PATH = /^[\w-]+(\.[\w-]+)*(\/[\w-]+(\.[\w-]+)*)*\.js$/;
const UI_ASSET_PATH = /^[\w-]+(\.[\w-]+)*(\/[\w-]+(\.[\w-]+)*)*$/;

/** One of `plugin`'s own UI modules, as text: the server sends a plugin's
 *  scripts as text/plain, so none runs from its URL, only as imported here
 *  (or, in a frame, by frame.html from this text). `here`: only of a plugin
 *  running here. */
export function moduleSource(plugin, path, { here = false } = {}) {
  path = String(path);
  if (!MODULE_PATH.test(path)) return Promise.reject(new Error(`not a module path: ${path}`));
  return api.pluginUi(plugin, path, { here });
}

/** One of `plugin`'s own static UI assets, as `{ bytes, content_type }`;
 *  `onProgress(loaded, total)` as it arrives (total 0 when unknown). */
function uiBytes(plugin, path, onProgress) {
  path = String(path);
  if (!UI_ASSET_PATH.test(path)) return Promise.reject(new Error(`not a UI asset path: ${path}`));
  return api.pluginUiBytes(plugin, path, typeof onProgress === 'function' ? onProgress : undefined);
}

/** One of `plugin`'s own UI modules, imported once (from a blob: URL of its
 *  text): its exports. The one way the shell runs a plugin's code, and
 *  never a server followed's: its screens only run framed. */
export function importModule(plugin, path) {
  const key = plugin + '/' + String(path);
  if (!modules.has(key)) {
    modules.set(key, moduleSource(plugin, path, { here: true }).then((source) => {
      const url = URL.createObjectURL(new Blob([source], { type: 'text/javascript' }));
      return import(url).finally(() => URL.revokeObjectURL(url));
    }).catch((e) => { modules.delete(key); throw e; }));
  }
  return modules.get(key);
}

export const HOST_API_VERSION = 1;

/** The longest text a dialog shows. */
const DIALOG_TEXT = 2000;

/** `value` as a plugin image's path on this app (`/api/v1/plugins/<id>/images/...`,
 *  as a frame's <img> asks for it), else null. */
function imageKey(value) {
  if (typeof value !== 'string' || !value.includes('/images/')) return null;
  try {
    const u = new URL(value, location.href);
    return u.origin === location.origin || u.origin === apiOrigin() ? pluginImagePath(u.pathname + u.search) : null;
  } catch {
    return null;
  }
}

/** The plugin whose image `path` is. */
const imagePlugin = (path) => decodeURIComponent(path.split('/')[4]);

/** Every plugin image's path in `value` (an answer), added to `into`. */
function collectImages(value, into, depth = 0) {
  if (depth > 12 || value == null) return;
  if (typeof value === 'string') {
    const key = imageKey(value);
    if (key) into.add(key);
  } else if (typeof value === 'object') {
    for (const v of Array.isArray(value) ? value : Object.values(value)) collectImages(v, into, depth + 1);
  }
}

/** A library page's query, held to `mediaType` when the screen has one. */
export function scoped(query, mediaType) {
  return mediaType ? { ...query, media_types: mediaType } : query;
}

/** `host`, as `plugin`'s framed screen calls it: its downloads asked of
 *  the user first (`askToSave`), since its code may call with no click of
 *  the user's; and what its `storage(name)` keeps, which a frame can't
 *  itself: `kept()`, all of it as the frame starts, and `keep`. */
export function framedHost(host, plugin) {
  const { all: kept, keep } = userStorage(host.user && host.user.id).framedPlugin(plugin);
  return { ...host, kept, keep, download: (name, data, type) => Promise.resolve().then(() => askToSave(plugin, name, data, type)) };
}

/** Whether `item` is one, as a merged view gives it. */
const isItem = (item) => !!item && typeof item === 'object'
  && ['title', 'plugin', 'media_type', 'id'].every((k) => typeof item[k] === 'string');

/** The names a screen may call, and nothing else. */
export const HOST_CALLS = ['calendar', 'libraryPage', 'search', 'mediaTypes', 'userTags', 'pluginNames', 'call', 'toast', 'navigate', 'showEntry', 'showItem', 'openItem', 'shelves', 'saveShelves', 'showPlugin', 'pinToHome', 'moduleSource', 'uiBytes', 'image', 'confirm', 'prompt', 'download', 'itemAssets', 'assetGrantUrl', 'itemProgress', 'saveItemProgress', 'refreshStyles', 'keep', 'following'];

/** The host API for `plugin`'s screen, shown to `user`. One a server
 *  followed runs is given `there`: `views`, that server's merged views,
 *  which it sees in place of this device's, and `here(plugin)`, whether a
 *  plugin runs here, whose items' files and progress aren't its to ask.
 *  `placeOf`: the `[plugin, media type, id]` its progress is kept for, when
 *  the copy opened is another plugin's. */
export function createHost({ plugin, user, mediaType = null, placeOf = null, doctor = false, branding = null, context = null, params = {}, showEntry = () => {}, showItem = () => {}, openItem = () => {}, shelves = { read: async () => [], write: async () => {} }, showPlugin = () => {}, pinToHome = () => Promise.resolve(), slot = () => null, refresh = () => Promise.resolve(), refreshStyles = () => Promise.resolve(), known = {}, there = null }) {
  // The images given to the screen: what it may show of other plugins'.
  // Only what the shell chose (its context, the merged views' answers):
  // never a path the screen could name itself, in its route's params or
  // its own backend's answers.
  const given = new Set();
  collectImages(context, given);
  const giving = (answer) => { collectImages(answer, given); return answer; };
  const clip = (text) => String(text ?? '').slice(0, DIALOG_TEXT);
  // What the shell already read (`known.mediaTypes()`, `known.plugins()`),
  // or, with none yet, the server's answer.
  const read = (name, ask) => {
    const had = known[name] ? known[name]() : null;
    return Array.isArray(had) && had.length ? Promise.resolve(had) : ask();
  };
  const views = there ? there.views : api;
  // Scoped strictly to the item this viewer/fill was opened for.
  const itemFor = async (what) => {
    if (!context || !context.plugin || !context.media_type || !context.item_id) throw new Error(`${what} requires an item context`);
    if (there && there.here(context.plugin)) throw new Error(`${what}: the item is this device's, and ${plugin} runs on its server`);
    return [context.plugin, context.media_type, context.item_id];
  };
  const placeFor = async (what) => {
    const item = await itemFor(what);
    return placeOf || item;
  };
  return {
    version: HOST_API_VERSION,
    user: user ? { id: user.id, name: user.name } : null,
    branding: branding ? {
      app_name: branding.app_name || 'palantarr',
      has_custom_logo: !!branding.has_custom_logo,
      logo_url: branding.logo_url || null,
      logo_animation: branding.logo_animation || 'hover',
      default_theme: branding.default_theme || null,
    } : { app_name: 'palantarr', has_custom_logo: false, logo_url: null, logo_animation: 'hover', default_theme: null },
    context,
    params,
    doctor,
    mediaType,
    calendar: (start, end, type) => views.calendar(start, end, mediaType || type).then(giving),
    libraryPage: (query) => views.libraryPage(scoped(query && typeof query === 'object' ? query : {}, mediaType)).then(giving),
    search: (q, type) => views.search(q, mediaType || type).then(giving),
    mediaTypes: () => read('mediaTypes', views.mediaTypes).then((types) => (mediaType ? types.filter((t) => t.id === mediaType) : types)).then(giving),
    userTags: () => views.userTags(),
    pluginNames: () => read('plugins', api.plugins).then((ps) => Object.fromEntries(ps.map((p) => [p.id, p.name]))),
    // A plugin's image, for a framed screen: its own requests go without the
    // login. Its own plugin's, or one it was given: not any by its path.
    image: (path) => {
      const key = imageKey(path);
      if (!key || (imagePlugin(key) !== plugin && !given.has(key))) {
        return Promise.reject(new Error(`not an image this screen was given: ${String(path).slice(0, 200)}`));
      }
      return pluginImage(key);
    },
    // How far this device's server is with the one it follows, for the
    // plugin's own changes; null when it follows none. With `look`, once
    // it has looked at that server's library again.
    following: async ({ look = false } = {}) => {
      const s = await (look ? api.syncNow({ look: true }) : api.syncStatus());
      if (!s || !s.following) return null;
      const pending = (s.pending_by_plugin || {})[plugin] || 0;
      return { server: s.following, pending, uncounted: !!s.uncounted, last_synced: s.last_synced || null, error: s.sign_in ? 'you need to sign in there again' : s.error || null };
    },
    confirm: (text) => confirmDialog(plugin, clip(text)),
    prompt: (text, value) => promptDialog(plugin, clip(text), value == null ? '' : String(value)),
    download: (name, data, type) => Promise.resolve().then(() => saveFile(name, data, type)),
    itemAssets: async () => api.itemAssets(...await itemFor('itemAssets')),
    assetGrantUrl: async (assetId) => {
      const item = await itemFor('assetGrantUrl');
      if (!assetId) throw new Error('assetGrantUrl requires an asset id');
      const { url, expires_in } = await usable(await api.assetGrant(...item, String(assetId)), () => api.assetGrant(...item, String(assetId), 'app'));
      return { url, expires_in };
    },
    itemProgress: async () => api.itemProgress(...await placeFor('itemProgress')),
    saveItemProgress: async (update) => api.saveItemProgress(...await placeFor('saveItemProgress'), update && typeof update === 'object' ? update : {}),
    // Only its own backend: never another plugin's.
    // A refused permission is announced, so the app can offer to review it.
    call: (method, path, options = {}) => api.pluginApp(plugin, String(method || 'GET').toUpperCase(), String(path || ''), options.query, options.body)
      .catch((e) => {
        if (e && e.permission) {
          window.dispatchEvent(new CustomEvent('palantarr:permission-refused', { detail: { plugin, permission: e.permission } }));
        }
        throw e;
      }),
    toast: (message, isError) => { toast(`${plugin}: ${String(message).slice(0, 300)}`, !!isError); },
    navigate: (route) => {
      // App routes only: a screen can't send the window elsewhere.
      if (typeof route === 'string' && /^#[a-z][\w-]*(\?[^\s]*)?$/i.test(route)) location.hash = route;
    },
    showEntry: (entry) => {
      // An entry as the merged calendar gives it: the inspector draws its
      // strings as text.
      if (entry && typeof entry === 'object' && typeof entry.title === 'string' && typeof entry.at === 'string') showEntry(entry);
    },
    showItem: (item) => { if (isItem(item)) showItem(item); },
    openItem: async (item) => { if (isItem(item)) await openItem(item); },
    shelves: async () => shelves.read(mediaType),
    saveShelves: async (list) => {
      if (!Array.isArray(list)) throw new Error('saveShelves takes a list');
      await shelves.write(mediaType, list);
    },
    showPlugin: (id, opts) => (typeof id === 'string'
      ? Promise.resolve(showPlugin(id, { settings: !!(opts && opts.settings) })).then(Boolean)
      : Promise.resolve(false)),
    pinToHome: (spec) => {
      if (!spec || typeof spec !== 'object' || typeof spec.widget !== 'string' || !spec.widget) {
        return Promise.reject(new Error('pinToHome requires a widget id'));
      }
      // A plugin may only pin its own widgets.
      const targetPlugin = typeof spec.plugin === 'string' && spec.plugin ? spec.plugin : plugin;
      if (targetPlugin !== plugin) {
        return Promise.reject(new Error('a plugin may only pin its own widgets'));
      }
      return Promise.resolve(pinToHome({
        plugin,
        widget: spec.widget,
        title: typeof spec.title === 'string' && spec.title.trim() ? spec.title.trim() : undefined,
        parameters: spec.parameters && typeof spec.parameters === 'object' ? { ...spec.parameters } : {},
        w: typeof spec.w === 'number' ? spec.w : undefined,
        h: typeof spec.h === 'number' ? spec.h : undefined,
      }));
    },
    // Not in HOST_CALLS: an element can't cross into a frame.
    slot: (id, context) => slot(String(id), context && typeof context === 'object' ? context : null),
    refresh: () => Promise.resolve(refresh()),
    refreshStyles: () => Promise.resolve(refreshStyles()).then(() => undefined),
    // Not in HOST_CALLS: a frame has its own, over what it's given and `keep`
    // (framedHost).
    storage: (name) => userStorage(user && user.id).pluginSlot(plugin, String(name)),
    // Not in HOST_CALLS: a frame imports its own copy.
    ...HOST_HELPERS,
    unanswered: (failures, name) => unanswered(failures, { name, doctor, settings: doctor ? (id) => showPlugin(id, { settings: true }) : null }),
    // Not in HOST_CALLS: a module's exports can't cross into a frame,
    // which imports moduleSource's text itself.
    module: (path) => importModule(plugin, path),
    moduleSource: (path) => moduleSource(plugin, path),
    uiBytes: (path, onProgress) => uiBytes(plugin, path, onProgress),
  };
}
