// The repository layout in docs/developing/palantarr/architecture.md: each
// crate's row is its Cargo.toml description, every other top-level folder's
// is below. `--check` fails when the table differs from this (a folder or
// crate added, removed or redescribed) instead of writing it.
// Run from the repository root (CI does, with --check).
import { execSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';

const DOC = 'docs/developing/palantarr/architecture.md';
const FOLDERS = {
  plugins: 'One folder per plugin, each movable to its own repository: its code, `values.yaml`, `Dockerfile`, screens and docs',
  web: "The only UI: plain HTML, JS and CSS with no build step; demo fixtures under `web/assets/demo`, where an item from a plugin that isn't a demo one says demo",
  deploy: 'Helm charts, shared container image bases, and local stack seed data',
  registry: "palantarr's official plugin registry index, icons and screenshots",
  docs: 'These documentation pages, also bundled into the web app',
  examples: 'A plugin in another language (Python), held to the contract',
  tools: 'Scripts: benchmarks, recording upstream answers, lifting a plugin out',
  assets: 'Logos and their every raster, made by `assets/icons.sh`',
};

const tracked = execSync('git ls-files', { encoding: 'utf8' }).split('\n').filter(Boolean);
const description = (toml) => readFileSync(toml, 'utf8').match(/^description = "(.*)"$/m)?.[1];
const rows = [];
const unknown = [];
for (const top of [...new Set(tracked.filter((f) => f.includes('/') && !f.startsWith('.')).map((f) => f.split('/')[0]))].sort()) {
  const crates = [...new Set(tracked.filter((f) => f.startsWith(`${top}/`) && /^[^/]+\/([^/]+\/)?Cargo\.toml$/.test(f)))];
  if (top in FOLDERS) rows.push([`${top}/`, FOLDERS[top]]);
  else if (crates.length) for (const toml of crates.sort()) rows.push([toml.replace(/\/?Cargo\.toml$/, '') || top, description(toml) ?? '']);
  else unknown.push(top);
}
const table = ['| Folder | What |', '|---|---|', ...rows.map(([f, what]) => `| \`${f}\` | ${what} |`)].join('\n');

const doc = readFileSync(DOC, 'utf8').replace(/\r/g, '');
const start = doc.indexOf('| Folder | What |');
const end = doc.indexOf('\n\n', start);
const next = doc.slice(0, start) + table + doc.slice(end);
const problems = [
  ...unknown.map((t) => `${t}/ has no row: describe it in .github/scripts/repo-layout.mjs`),
  ...rows.filter(([, what]) => !what).map(([f]) => `${f} has no description in its Cargo.toml`),
];
if (process.argv.includes('--check')) {
  if (next !== doc) problems.push(`${DOC}'s layout is stale: node .github/scripts/repo-layout.mjs`);
} else writeFileSync(DOC, next);
for (const p of problems) console.error(p);
if (problems.length) process.exit(1);
console.log(process.argv.includes('--check') ? 'ok   the repository layout is current' : `wrote ${DOC}`);
