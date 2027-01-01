// `./palantarr.sh sweep` runs one at a time, by a lock that one cut short
// leaves behind: nothing was swept again for weeks.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, rmSync, utimesSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const REPO = fileURLToPath(new URL("../../../", import.meta.url));

/** What a sweep says in a checkout whose lock is `hours` old. */
function swept(hours) {
  const dir = mkdtempSync(join(tmpdir(), "palantarr-sweep-"));
  try {
    for (const f of ["palantarr.sh", ".github/scripts", "registry/index.yaml"]) cpSync(join(REPO, f), join(dir, f), { recursive: true });
    for (const d of ["target", ".sweeping"]) mkdirSync(join(dir, d));
    const then = new Date(Date.now() - hours * 3600_000);
    utimesSync(join(dir, ".sweeping"), then, then);
    const env = { ...process.env };
    delete env.PALANTARR_HOME;
    const { stdout, stderr } = spawnSync("bash", ["./palantarr.sh", "sweep"], { cwd: dir, env, encoding: "utf8" });
    return { said: stdout + stderr, locked: existsSync(join(dir, ".sweeping")) };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test("a sweep waits for one that's running, not for one that was cut short", () => {
  const running = swept(0);
  assert.match(running.said, /already running/);
  assert.equal(running.locked, true, "the other's lock is left");
  const cut = swept(7);
  assert.match(cut.said, /target\/: 0 GB/);
  assert.equal(cut.locked, false);
});
