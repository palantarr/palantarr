// A plugin with something to look at has a picture of it in the store: one
// with a screen of its own or a library, a `view`; one with a Home widget, a
// `widget` (registry/index.yaml's `screenshots`). Those without are in
// .github/listing-pictures.json, which only shrinks: a new one fails, and so
// does one there that has its picture now. A picture is added as
// docs/developing/palantarr/browser-tests.md says.
//
//   node .github/scripts/listing-pictures.mjs [--update]
//
// `--update` writes the baseline, for what was pictured.
//
// Needs `cargo build --bins` first.
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { plugins, root } from './lib/manifests.mjs';
import { compare } from './silent-failures.mjs';

const BASELINE = '.github/listing-pictures.json';

/** The kinds of picture `manifest`'s plugin should have. */
export function shows({ views = [], offers = [], fills = [] }) {
  const kinds = [];
  if (views.length || offers.some((o) => o.capability === 'library')) kinds.push('view');
  if (fills.some((f) => f.slot === 'home.widget')) kinds.push('widget');
  return kinds;
}

/** The kinds of picture each plugin has in `index` (the YAML text), by id. */
export function pictured(index) {
  const out = new Map();
  let kinds;
  for (const line of index.split('\n')) {
    const entry = /^ {2}- id: (\S+)$/.exec(line);
    if (entry) out.set(entry[1], kinds = []);
    const kind = /^ {8}kind: (\S+)$/.exec(line);
    if (kind) kinds.push(kind[1]);
  }
  return out;
}

/** What the plugins `index` lists show, by `manifests`, and have no picture of. */
export function missing(index, manifests) {
  return [...pictured(index)].flatMap(([id, has]) => shows(manifests[id].manifest).filter((kind) => !has.includes(kind)).map((text) => ({ path: id, text })));
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const now = missing(readFileSync(join(root, 'registry/index.yaml'), 'utf8').replace(/\r/g, ''), plugins(root));
  const baseline = join(root, BASELINE);
  if (process.argv[2] === '--update') {
    writeFileSync(baseline, `${JSON.stringify(now, null, 2)}\n`);
    console.log(`${BASELINE}: ${now.length}`);
  } else {
    const { added, gone } = compare(JSON.parse(readFileSync(baseline, 'utf8')), now);
    for (const f of added) console.error(`FAIL ${f.path} has a ${f.text} and no picture of it in registry/index.yaml`);
    for (const f of gone) console.error(`FAIL pictured, so take it out of ${BASELINE} (--update): ${f.path}'s ${f.text}`);
    if (added.length || gone.length) process.exit(1);
    console.log(`ok   every plugin's view and widget is pictured but the ${now.length} in ${BASELINE}`);
  }
}
