// A new minikube profile asks for no more memory than Docker has: minikube
// refuses to start one that does, and CI's machine has less than the default.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';

const script = readFileSync(new URL('../../../palantarr.sh', import.meta.url), 'utf8').replace(/\r/g, '');
const fn = /^cluster_memory\(\) \{\n[\s\S]*?^\}/m.exec(script)?.[0];

/** What a profile is given where Docker has `mb`, with the setting `asked`. */
function given(mb, asked = '') {
  const docker = mb === null ? 'docker() { return 1; }' : `docker() { echo ${mb * 1024 * 1024}; }`;
  return Number(execFileSync('bash', ['-c', `${docker}\n${fn}\ncluster_memory`], { encoding: 'utf8', env: { ...process.env, PALANTARR_MINIKUBE_MEMORY: asked } }));
}

test('a profile fits the machine: the default, or what there is of it', () => {
  assert.ok(fn, 'palantarr.sh says what a profile is given');
  assert.equal(given(32000), 16384);
  const runner = given(15983);
  assert.ok(runner < 15983 && runner >= 15000, `a runner's ${runner}`);
  assert.equal(given(32000, '20000'), 20000, 'a size set is the one asked for');
  assert.equal(given(15983, '20000'), 20000, 'and minikube says why it is refused');
  assert.equal(given(null), 16384, 'Docker not saying');
  assert.match(script, /--memory="\$\(cluster_memory\)"|MK_MEMORY="\$\(cluster_memory\)"/, 'and it starts with that');
});
