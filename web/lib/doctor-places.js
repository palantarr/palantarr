// Where a failing check is resolved, as buttons: what the server says of it
// (`resolves`), for who may do it and where it leads somewhere.

/** The buttons for check `c`'s places, each { label, open } for a plugin's
 *  details ({ plugin, at }) or { label, href } for the plugin store.
 *  `manages`: may manage plugins; `demo`: no server, so no settings to set;
 *  `store`: whether a plugin store is live; `name`: a
 *  plugin's, by its id. A place this app doesn't know is left out. */
export function placesOf(c, { manages, demo, store, name }) {
  if (!manages) return [];
  const kinds = {
    plugin: (r) => ({ label: `Open ${name(r.plugin)}`, open: { plugin: r.plugin } }),
    settings: (r) => (demo ? kinds.plugin(r) : { label: `${name(r.plugin)} settings`, open: { plugin: r.plugin, at: 'settings' } }),
    permissions: (r) => (demo ? kinds.plugin(r) : { label: `${name(r.plugin)} permissions`, open: { plugin: r.plugin, at: 'permissions' } }),
    store: (r) => store && {
      label: `Find ${r.capability}`,
      href: `#plugins?${new URLSearchParams({ capability: r.capability })}`,
    },
  };
  return (c.resolves || []).map((r) => Object.hasOwn(kinds, r.at) && kinds[r.at](r)).filter(Boolean);
}
