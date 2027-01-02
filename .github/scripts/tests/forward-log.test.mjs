// The stack is reached through a port-forward: when it drops, what it said
// is kept, and shown beside the browser specs it failed.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const script = readFileSync('palantarr.sh', 'utf8');
const fn = (name) => script.match(new RegExp(`^${name}\\(\\) \\{\\n[\\s\\S]*?^\\}`, 'm'))[0];

test('a port-forward that drops says why, where the browser specs failed', () => {
  const dir = mkdtempSync(join(tmpdir(), 'forward-'));
  try {
    const at = dir.replaceAll('\\', '/');
    const { stdout, stderr } = spawnSync('bash', ['-c', `
      HERE="${at}" FORWARD_PIDFILE="${at}/f.pid" FORWARD_LOG="${at}/f.log" HOST=h HTTP_PORT=1 PROFILE=p INGRESS_NS=n INGRESS_SVC=s
      info() { echo "$*"; }; warn() { echo "$*"; }; url() { echo u; }; sleep() { :; }; seq() { echo 1; }
      curl() { return 1; }; kubectl() { echo "error: lost connection to pod" >&2; }
      nohup() { "$@"; }
      ${fn('forward_start')}
      ${fn('assert_browser')}
      forward_start; wait
      assert_browser`], { encoding: 'utf8' });
    assert.match(stdout, /browser specs failed/, stderr);
    assert.match(stdout, /lost connection to pod/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
