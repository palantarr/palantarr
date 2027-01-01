// `verify` holds the running stack to a build: with published images, the one
// they say they are. An empty one matched no server, and any web app.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';

const script = readFileSync(new URL('../../../palantarr.sh', import.meta.url), 'utf8').replace(/\r/g, '');
const fn = (name) => new RegExp(`^${name}\\(\\) \\{\\n[\\s\\S]*?^\\}`, 'm').exec(script)[0];

/** What `published_stamp` makes of an image whose environment is `env`. */
function stamp(env) {
  const run = `docker() { printf '%s\\n' "$ENV"; }\ndie() { echo "$1" >&2; exit 1; }\n${fn('published_stamp')}\npublished_stamp made-up:1\necho "$BUILD_STAMP $BUILD_COMMIT"`;
  return spawnSync('bash', ['-euo', 'pipefail', '-c', run], { encoding: 'utf8', env: { ...process.env, ENV: env } });
}

test('a published image says which build the stack is held to', () => {
  assert.equal(stamp('PATH=/bin\nPALANTARR_VERSION=1.2.3\nPALANTARR_COMMIT=abc1234').stdout.trim(), '1.2.3 abc1234');
});

test('one that says nothing stops the run, and is never compared as empty', () => {
  const { status, stderr } = stamp('PATH=/bin');
  assert.equal(status, 1);
  assert.match(stderr, /doesn't say which build/);
});

test('it is read where the images are pulled, and never given over them', () => {
  assert.match(fn('build_and_load'), /docker pull[\s\S]*published_stamp[\s\S]*\n  else\n/);
  assert.match(fn('deploy'), /\[ -n "\$\{PALANTARR_IMAGES_FROM:-\}" \] \|\| .*STAMP_ARGS=\(--set/);
});
