// The copy-paste ratchet (BACKLOG 163): jscpd's report against the
// checked-in baseline, `.github/clones.json`. A clone not in the baseline
// fails; so does a baseline clone that's gone, so the baseline only shrinks.
// A clone is known by its text, whitespace aside, so code that moves keeps
// its place in the baseline.
//
//   node .github/scripts/clones.mjs <jscpd-report.json> [--update]
//
// `--update` writes the baseline from the report: for removing what was fixed,
// never for taking a new clone in. Run by clones.sh.
import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

export const BASELINE = '.github/clones.json';

const span = (f) => `${f.name.split('\\').join('/')}:${f.start}-${f.end}`;

/** The report's clones, each with its id (a hash of its text) and its places. */
export function clones(report) {
  return report.duplicates
    .map((d) => ({
      id: createHash('sha256').update(d.fragment.replace(/\s+/g, ' ').trim()).digest('hex').slice(0, 16),
      files: [span(d.firstFile), span(d.secondFile)],
    }))
    .sort((a, b) => a.id.localeCompare(b.id) || a.files.join().localeCompare(b.files.join()));
}

/** What `now` adds to the baseline, and what the baseline holds that's gone, as multisets of ids. */
export function compare(baseline, now) {
  const left = (from, take) => {
    const counts = new Map();
    for (const c of take) counts.set(c.id, (counts.get(c.id) ?? 0) + 1);
    return from.filter((c) => {
      const n = counts.get(c.id) ?? 0;
      if (n === 0) return true;
      counts.set(c.id, n - 1);
      return false;
    });
  };
  return { added: left(now, baseline), gone: left(baseline, now) };
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const now = clones(JSON.parse(readFileSync(process.argv[2], 'utf8')));
  if (process.argv.includes('--update')) {
    writeFileSync(BASELINE, `${JSON.stringify(now, null, 2)}\n`);
    console.log(`${BASELINE}: ${now.length} clones`);
  } else {
    const { added, gone } = compare(JSON.parse(readFileSync(BASELINE, 'utf8')), now);
    for (const c of added) console.log(`FAIL a new clone: ${c.files.join(' and ')}`);
    for (const c of gone) console.log(`FAIL fixed, so remove it from ${BASELINE} (--update): ${c.files.join(' and ')}`);
    if (added.length || gone.length) process.exit(1);
    console.log(`ok   ${now.length} clones, none new`);
  }
}
