// What a plugin offers for which media type, read from its manifest as the
// server reads it; and so the media types a view that takes one lists.

/** Whether plugin `p` (its manifest) offers `service` for media type `type`:
 *  an offer naming media types is for those, one naming none for the
 *  plugin's own (any, for a plugin of none). One not set up offers nothing. */
export function offersFor(p, service, type) {
  if (!p || p.unconfigured) return false;
  const own = p.media_types || [];
  return ((p && p.offers) || []).some((o) => o.capability === service && (o.media_types && o.media_types.length
    ? o.media_types.includes(type)
    : !own.length || own.some((t) => t.id === type)));
}

/** The media types (the server's merged answer) a view that takes one lists:
 *  those a plugin offers what the view reads for. One that names nothing it
 *  reads lists them all. */
export function viewTypes(v, mediaTypes) {
  const reads = (v && v.reads) || [];
  if (!reads.length) return mediaTypes;
  return mediaTypes.filter((t) => (t.services || []).some((s) => reads.includes(s)));
}
