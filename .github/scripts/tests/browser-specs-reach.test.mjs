// The browser specs' container reaches a stack forwarded to this machine's
// loopback (tests/e2e/run.sh): Docker Desktop has a name for it, and Linux
// has none, only its own network. docker and uname are stand-ins.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const SCRIPT = fileURLToPath(new URL('../../../tests/e2e/run.sh', import.meta.url));

/** What docker is asked on the system `on`. */
function asked(on) {
  const dir = mkdtempSync(join(tmpdir(), 'browser-specs-'));
  try {
    writeFileSync(join(dir, 'docker'), '#!/usr/bin/env bash\necho "$*"\n', { mode: 0o755 });
    writeFileSync(join(dir, 'uname'), `#!/usr/bin/env bash\necho ${on}\n`, { mode: 0o755 });
    const { status, stdout, stderr } = spawnSync('bash', ['-c', 'export PATH="$PWD:$PATH"; exec bash "$1" http://stack.localhost:8090', 'bash', SCRIPT], { cwd: dir, encoding: 'utf8' });
    assert.equal(status, 0, stderr);
    return stdout;
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test("on Linux, by the machine's own network", () => {
  const said = asked('Linux');
  assert.match(said, /--network host --add-host stack\.localhost:127\.0\.0\.1 /);
  assert.match(said, /E2E_RESOLVE=MAP stack\.localhost 127\.0\.0\.1 /);
  assert.doesNotMatch(said, /host\.docker\.internal/);
});

test("with Docker Desktop, by its name for the machine", () => {
  const said = asked('MINGW64_NT');
  assert.match(said, /--add-host stack\.localhost:host-gateway /);
  assert.match(said, /E2E_RESOLVE=MAP stack\.localhost host\.docker\.internal /);
  assert.doesNotMatch(said, /--network host/);
});
