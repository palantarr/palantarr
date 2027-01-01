// No feature lands without the changelog: a commit whose subject is a
// `feat` since CHANGELOG.md last changed fails. Judged on committed
// history (HEAD), so a run before and after the commit, here or in CI,
// agree: a feat commit that touches CHANGELOG.md covers itself. A
// shallow clone cut at or before that change can't tell, and passes
// saying so. Run from the repository root (CI does).
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

const FEAT = /^feat(\([^)]*\))?!?:/;

// lastChange: the sha of CHANGELOG.md's last commit (or null); since: the
// commits after it, { sha, subject }; shallow: the clone's boundary shas.
export function changelogVerdict({ lastChange, since, shallow }) {
  const at = lastChange?.slice(0, 8);
  if (!lastChange) return { ok: true, message: 'note CHANGELOG.md has no commit in this history: nothing to compare' };
  if (shallow.has(lastChange)) {
    return { ok: true, message: `note the history is shallow at ${at}: CHANGELOG.md's last change can't be told` };
  }
  const feats = since.filter((c) => FEAT.test(c.subject));
  if (feats.length) {
    const list = feats.map((c) => `  ${c.sha} ${c.subject}`).join('\n');
    return { ok: false, message: `feat commits since CHANGELOG.md last changed (${at}): add them under Unreleased\n${list}` };
  }
  return { ok: true, message: `ok   CHANGELOG.md has every feat commit since ${at}` };
}

const git = (...args) => execFileSync('git', args, { encoding: 'utf8' }).trim();

function read() {
  const lastChange = git('log', '-1', '--format=%H', '--', 'CHANGELOG.md') || null;
  const since = lastChange
    ? git('log', '--format=%h %s', `${lastChange}..HEAD`)
        .split(/\r?\n/)
        .filter(Boolean)
        .map((l) => ({ sha: l.slice(0, l.indexOf(' ')), subject: l.slice(l.indexOf(' ') + 1) }))
    : [];
  const file = git('rev-parse', '--git-path', 'shallow');
  const shallow = new Set(existsSync(file) ? readFileSync(file, 'utf8').split(/\r?\n/).filter(Boolean) : []);
  return { lastChange, since, shallow };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const v = changelogVerdict(read());
  (v.ok ? console.log : console.error)(v.message);
  if (!v.ok) process.exit(1);
}
