// Every relative link in the repository's markdown resolves: the file, and
// the heading its #anchor names. Run from the repository root (CI does). In
// a repository lifted out of this one, a link may name one of this one's
// files too: the app opens both the same.
import { execSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { posix as path } from 'node:path';
import { fileURLToPath } from 'node:url';

const own = fileURLToPath(new URL('../../', import.meta.url));
/** Where the repository path `p` is: here, else in palantarr's own. */
const find = (p) => [p, own + p].find((at) => existsSync(at));

const slug = (h) => h.trim().toLowerCase().replace(/[^\p{L}\p{N}\s_-]/gu, '').replace(/\s/g, '-');
function anchors(text) {
  // A CRLF checkout (Git on Windows) leaves a CR on every heading.
  text = text.replace(/\r/g, '');
  const found = new Set();
  let fence = false;
  for (const line of text.split('\n')) {
    if (/^```/.test(line)) fence = !fence;
    const m = !fence && line.match(/^#{1,6} (.+)$/);
    if (m) found.add(slug(m[1]));
  }
  return found;
}

// Vendored files, copied demo fixtures, and the changelog (which names files as they were) aside.
const files = [...new Set(execSync('git ls-files --cached --others --exclude-standard "*.md"').toString().trim().split(/\r?\n/))]
  .filter((f) => f && existsSync(f) && !f.includes('/vendor/') && !f.startsWith('web/assets/demo/') && f !== 'CHANGELOG.md');
const broken = [];
for (const file of files) {
  const text = readFileSync(file, 'utf8').replace(/`[^`\n]*`/g, '');
  for (const [, href] of text.matchAll(/\]\(([^)\s]+)\)/g)) {
    if (/^(https?:|mailto:|data:|\/)/.test(href)) continue;
    const [p, anchor] = href.split('#');
    const target = find(p ? path.normalize(path.join(path.dirname(file), p)) : file);
    if (!target) broken.push(`${file}: ${href}`);
    else if (anchor && target.endsWith('.md') && !anchors(readFileSync(target, 'utf8')).has(anchor)) broken.push(`${file}: ${href} (no such heading)`);
  }
}
// Every committed doc is in the docs viewer's index (docs/README.md).
const index = existsSync('docs/README.md') ? readFileSync('docs/README.md', 'utf8') : '';
for (const doc of execSync('git ls-files "docs/*.md"').toString().trim().split(/\r?\n/).filter(Boolean)) {
  const rel = doc.slice('docs/'.length);
  if (rel !== 'README.md' && !index.includes(`](${rel})`)) broken.push(`docs/README.md: no link to ${rel}`);
}
if (broken.length) {
  console.error(`Broken links:\n${broken.join('\n')}`);
  process.exit(1);
}
console.log(`${files.length} markdown files, every relative link resolves`);
