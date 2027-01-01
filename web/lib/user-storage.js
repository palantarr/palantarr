// This browser's storage, kept apart per signed-in user (their id from
// /api/v1/me): on a shared browser one user's searches, filters and last
// page aren't the next one's.

import { browserStore } from './api.js';
import { valueSlot } from './el.js';

/** The most a plugin's framed screens keep: values, a name's length, and a
 *  value's. */
const FRAMED = { values: 50, name: 200, text: 64 * 1024 };

/** `store` (this browser's) for user `userId`: `slot(name)` is one value of
 *  theirs, `{ get, set, getJson, setJson }`; a null set removes it;
 *  `pluginSlot(plugin, name)` one a plugin's screen keeps (the host API's
 *  `storage(name)`); `framedPlugin(plugin)` the same values for its framed
 *  screens, which can't reach this storage: `all()`, given as one starts,
 *  and `keep(name, text or null)`, asked by one. Blocked storage, or no user yet, reads null and keeps
 *  nothing. */
export function userStorage(userId, store = browserStore()) {
  const prefix = userId ? `palantarr.user.${encodeURIComponent(userId)}.` : null;
  const attempt = (f, fallback = null) => {
    if (!prefix || !store) return fallback;
    try { return f(); } catch { return fallback; } // told: storage blocked, so nothing kept
  };
  const storage = {
    slot(name) {
      const key = prefix + name;
      const get = () => attempt(() => store.getItem(key));
      const set = (value) => attempt(() => (value == null ? store.removeItem(key) : store.setItem(key, value)));
      return valueSlot(get, set);
    },
    pluginSlot: (plugin, name) => storage.slot(`plugin.${plugin}.${name}`),
    framedPlugin(plugin) {
      const all = () => attempt(() => {
        const under = `${prefix}plugin.${plugin}.`;
        const keys = Array.from({ length: store.length }, (_, n) => store.key(n)).filter((k) => k && k.startsWith(under));
        return Object.fromEntries(keys.map((k) => [k.slice(under.length), store.getItem(k)]));
      }, {});
      const keep = (name, value) => {
        if (typeof name !== 'string' || !name || name.length > FRAMED.name) throw new Error('not a name to keep a value by');
        if (value !== null) {
          if (typeof value !== 'string') throw new Error(`${name}: only text is kept`);
          if (value.length > FRAMED.text) throw new Error(`${name}: over 64 KiB`);
          const had = all();
          if (!(name in had) && Object.keys(had).length >= FRAMED.values) throw new Error(`${name}: ${FRAMED.values} values are kept already`);
        }
        storage.pluginSlot(plugin, name).set(value);
      };
      return { all, keep };
    },
  };
  return storage;
}
