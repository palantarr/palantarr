// The Plugins page's own table, shown while no plugin store runs: each live
// plugin, its state named as the store names it.

/** Seconds without a heartbeat (every 30) before a plugin is "Not heard
 *  from": the store's own threshold (the registry plugin's `QUIET_SECS`). */
const QUIET_SECS = 65;

/** What else a plugin adds, by its manifest's name for it: counted. */
const COUNTED = [
  ['fills', 'widget'], ['slots', 'widget slot'], ['datasets', 'dataset'], ['reports', 'report'],
  ['frontends', 'frontend'], ['jobs', 'scheduled job'], ['docs', 'docs page'],
];

/** Every live plugin, once. */
export function pluginRows(live) {
  return live.map((p) => ({
    id: p.id, name: p.name, version: p.version, plugin: p,
    state: p.last_seen_secs > QUIET_SECS ? 'Not heard from' : p.off ? 'Off' : 'Running',
    provides: provides(p),
  }));
}

/** What a plugin adds: its media types, what it implements, and what it puts
 *  in the app, so no plugin reads as doing nothing. */
function provides(p) {
  const out = (p.media_types || []).map((t) => ({ text: t.name, dot: t.id }));
  // The services it offers, by name.
  const offers = [...new Set((p.offers || []).map((o) => o.capability))];
  if (offers.length) out.push({ text: `offers ${offers.join(', ')}` });
  for (const v of p.views || []) out.push({ text: `${v.label} (view)` });
  for (const v of p.viewers || []) out.push({ text: `${v.label} (viewer)` });
  for (const [key, one] of COUNTED) {
    const n = (p[key] || []).length;
    if (n) out.push({ text: `${n} ${one}${n === 1 ? '' : 's'}` });
  }
  return out;
}
