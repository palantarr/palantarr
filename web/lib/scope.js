// What a screen, and everything drawn inside it, may reach: the media types
// it's for, and the fills of them. A root (Home, an untyped view, an admin
// page) holds every one; a view for a type, or the inspector for an item,
// holds that type; a child is handed its parent's scope, or a narrower one,
// and has no other path to the app's fills.
//
//   makeScope(fills, mediaTypes)  a scope over the server's fills (each
//                                 item.* fill with its media_types resolved);
//                                 no mediaTypes: the app's root
//   scope.mediaTypes              its types; null at the root
//   scope.mediaType               its one type, if it has one (a host's)
//   scope.fills(slot)             the slot's fills it may draw: an item.*
//                                 slot's for its types only; a tag.* slot's
//                                 in every scope (a tag is of no one type);
//                                 another slot's at the root only
//   scope.narrow(types)           a child's scope: the types of `types` it holds
//   scope.forItem(item)           a child's scope for one item

/** In a fill's media_types: every media type. */
export const ANY_MEDIA_TYPE = '*';

const isForAnItem = (slot) => slot.startsWith('item.');
const isForATag = (slot) => slot.startsWith('tag.');

export function makeScope(fills, mediaTypes = null) {
  const types = mediaTypes ? Object.freeze([...new Set(mediaTypes)]) : null;
  const holds = (t) => types === null || types.includes(t);
  const shows = (f) => {
    if (isForAnItem(f.slot)) return types !== null && types.length > 0 && (f.media_types || []).some((t) => t === ANY_MEDIA_TYPE || types.includes(t));
    return isForATag(f.slot) || types === null;
  };
  const scope = {
    mediaTypes: types,
    mediaType: types && types.length === 1 ? types[0] : null,
    fills: (slot) => fills.filter((f) => f.slot === slot && shows(f)),
    narrow: (within) => makeScope(fills, (within || []).filter(holds)),
    forItem: (item) => scope.narrow(item && item.media_type ? [item.media_type] : []),
  };
  return Object.freeze(scope);
}
