// The demo's library paging (web/lib/library-page.js), held to the same
// corpus as the server's (crates/server/tests/library_page_cases.json).
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { libraryPage } from '../../web/lib/library-page.js';

const corpus = JSON.parse(readFileSync(fileURLToPath(new URL('../../crates/server/tests/library_page_cases.json', import.meta.url)), 'utf8'));
const failed = [];
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
// Objects compare by keys, whatever their order.
const sorted = (v) => (v && typeof v === 'object' && !Array.isArray(v)
  ? Object.fromEntries(Object.keys(v).sort().map((k) => [k, sorted(v[k])]))
  : v);

for (const c of corpus.cases) {
  const got = libraryPage(corpus.library, c.query);
  if (got.total !== c.total) failed.push(`${c.name}: total ${got.total} (want ${c.total})`);
  if (c.rows) {
    const rows = got.rows.map((r) => [r.group ?? null, r.plugin, r.id]);
    if (!same(rows, c.rows)) failed.push(`${c.name}: rows ${JSON.stringify(rows)} (want ${JSON.stringify(c.rows)})`);
  }
  for (const [k, v] of Object.entries(c.facets || {})) {
    if (!same(sorted(got.facets[k]), sorted(v))) failed.push(`${c.name}: facets.${k} ${JSON.stringify(got.facets[k])} (want ${JSON.stringify(v)})`);
  }
}
if (failed.length) {
  console.error(failed.join('\n'));
  process.exit(1);
}
console.log(`${corpus.cases.length} library page cases, as the server cuts them`);
