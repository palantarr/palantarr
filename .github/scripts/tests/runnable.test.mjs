// A script with a shebang is run by its path somewhere, which Linux and macOS
// refuse unless git has it as runnable. Windows runs it either way, so a
// checkout there never shows the mistake.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const REPO = fileURLToPath(new URL('../../..', import.meta.url));

test('every shell script with a shebang is runnable in git', () => {
  const tracked = execFileSync('git', ['ls-files', '-s', '-z', '--', '*.sh', '.githooks'], { cwd: REPO, encoding: 'utf8' });
  const not = tracked.split('\0').filter(Boolean).map((line) => /^(\d+) \S+ \d\t(.*)$/s.exec(line))
    .filter(([, mode, path]) => mode !== '100755' && readFileSync(`${REPO}/${path}`, 'utf8').startsWith('#!'))
    .map(([, , path]) => path);
  assert.deepEqual(not, [], 'git update-index --chmod=+x <file>');
});
