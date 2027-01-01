// The user's own shelves: a library's filters saved under a name, kept in
// their settings (`saved_library_filters`), so on every device of theirs.
// Each is for one media type, or for every one (`*`, a library's root); the
// sidebar links a type's under it, and the library shows them as rows.
//
//   { id, media_type, label, q, owned, filters, types, plugin, shelf }
//
// `owned` is `yes`, `no` or none; `shelf` one every library has
// (`in_progress`, `finished`, `added`); `types` and `plugin`, a root's.

/** The media type of a shelf over every one. */
export const EVERY_TYPE = '*';
/** The most shelves one media type has, and the longest name of one. */
const MOST = 50;
const LABEL_MAX = 200;

const word = (v) => (typeof v === 'string' ? v : '');

/** `s` as it's kept, for `type`: only what a shelf has; null, it isn't one. */
function clean(s, type) {
  const label = word(s && s.label).trim().slice(0, LABEL_MAX);
  if (!label || !word(s.id)) return null;
  const filters = s.filters && typeof s.filters === 'object' ? s.filters : {};
  return {
    id: s.id,
    media_type: type,
    label,
    q: word(s.q),
    owned: word(s.owned),
    filters: Object.fromEntries(Object.entries(filters).filter(([, v]) => word(v).trim() !== '')),
    ...(Array.isArray(s.types) && s.types.length ? { types: s.types.filter((t) => typeof t === 'string') } : {}),
    ...(word(s.plugin) ? { plugin: s.plugin } : {}),
    ...(word(s.shelf) ? { shelf: s.shelf } : {}),
  };
}

/** Of `all` the user's, those for `type`, in their order. */
export function shelvesOf(all, type) {
  return (Array.isArray(all) ? all : []).filter((s) => s && s.media_type === type).map((s) => clean(s, type)).filter(Boolean);
}

/** `all` with `type`'s as `list` has them: added, renamed, moved or gone.
 *  Another type's stay as they are. */
export function withShelves(all, type, list) {
  const others = (Array.isArray(all) ? all : []).filter((s) => s && s.media_type !== type);
  return [...others, ...shelvesOf((Array.isArray(list) ? list : []).slice(0, MOST).map((s) => ({ ...s, media_type: type })), type)];
}
