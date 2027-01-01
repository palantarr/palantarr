// Where the Doctor's checks stand on its page: failures first (critical
// before warning), then by label. Checks arrive as they finish, so each is
// placed by this, never by when it came.

const rank = (c) => (c.ok ? 2 : c.severity === 'critical' ? 0 : 1);

export function byStanding(a, b) {
  return rank(a) - rank(b) || String(a.label).localeCompare(String(b.label)) || String(a.id).localeCompare(String(b.id));
}

/** Where `check` goes among `shown` (already in order). */
export function placeOf(shown, check) {
  const i = shown.findIndex((s) => byStanding(check, s) < 0);
  return i < 0 ? shown.length : i;
}
