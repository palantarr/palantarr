// What a script ends is the process it started, and no other program
// (lib/stop.sh): Git Bash's `kill` ends all that Windows says has that
// parent.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import '../lib/own-git.mjs';

const alive = (pid) => { try { process.kill(pid, 0); return true; } catch { return false; } };

test('the process is ended, and a program of its own that it left is not', () => {
  const dir = mkdtempSync(path.join(tmpdir(), 'palantarr-stop-'));
  const at = (name) => path.join(dir, name).replaceAll('\\', '/');
  writeFileSync(at('parent.mjs'), `
    import { spawn } from 'node:child_process';
    import { writeFileSync } from 'node:fs';
    const wait = 'setTimeout(() => {}, 60000)';
    const left = spawn(process.execPath, ['-e', wait], { detached: true, stdio: 'ignore', windowsHide: true });
    left.unref();
    writeFileSync(process.argv[2], process.pid + ' ' + left.pid);
    setTimeout(() => {}, 60000);`);
  let left;
  try {
    execFileSync('bash', ['-c', `
      . .github/scripts/lib/stop.sh
      node "$1" "$2" > /dev/null 2>&1 &
      for _ in $(seq 1 150); do [ -s "$2" ] && break; sleep 0.2; done
      stop_process $!
      wait $! 2>/dev/null
      true`, 'stop', at('parent.mjs'), at('pids')], { stdio: 'ignore', timeout: 60_000 });
    const [parent, other] = readFileSync(at('pids'), 'utf8').split(' ').map(Number);
    left = other;
    assert.ok(!alive(parent), 'what was started is ended');
    assert.ok(alive(left), 'and nothing else');
  } finally {
    if (left && alive(left)) process.kill(left);
    rmSync(dir, { recursive: true, force: true });
  }
});

test('no script ends a process another way', () => {
  const scripts = execFileSync('git', ['ls-files', '*.sh'], { encoding: 'utf8' }).split('\n').filter(Boolean);
  const other = scripts.filter((f) => f !== '.github/scripts/lib/stop.sh').flatMap((f) => readFileSync(f, 'utf8').split('\n')
    .map((line, i) => ({ line, at: `${f}:${i + 1}` }))
    // `kill -0` only asks whether it's there.
    .filter(({ line }) => !/^\s*#/.test(line) && /(^|[\s;&|'"(])(p?kill|killall)\s+(?!-0\b)["$%-]/.test(line))
    .map(({ at }) => at));
  assert.ok(scripts.length > 20, 'the scripts are found');
  assert.deepEqual(other, []);
});
