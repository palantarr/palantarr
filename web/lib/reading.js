// Links to a view by what it reads, naming no plugin: `#view?reads=library`
// is whichever view browses the library, so a plugin can link to it and
// still work when that view's plugin is swapped for another.

/** The view of `views` browsing `what` by media type, or undefined. */
export const viewReading = (views, what) => (views || []).find((v) => v.by_media_type && (v.reads || []).includes(what));

/** `hash`, its view named by what it `reads` now named by its plugin and
 *  id, its other parameters kept; as it is when it names a plugin, or no
 *  view of `views` reads that. */
export function resolved(hash, views) {
  const [route, query] = String(hash || '').split('?');
  if (route !== '#view' || !query) return hash;
  const { reads, ...rest } = Object.fromEntries(new URLSearchParams(query));
  const v = reads && !rest.plugin && viewReading(views, reads);
  return v ? `#view?${new URLSearchParams({ plugin: v.plugin, id: v.id, ...rest })}` : hash;
}
