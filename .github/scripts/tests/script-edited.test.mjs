// `./palantarr.sh` runs for minutes, and may be edited or committed over
// meanwhile: a run goes by the script as it was when it started.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, cpSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const REPO = fileURLToPath(new URL("../../../", import.meta.url));

test("a run whose script is changed under it ends as it would have", () => {
  const dir = mkdtempSync(join(tmpdir(), "palantarr-edited-"));
  try {
    for (const f of ["palantarr.sh", ".github/scripts", "registry/index.yaml"]) cpSync(join(REPO, f), join(dir, f), { recursive: true });
    for (const d of ["target", "bin"]) mkdirSync(join(dir, d));
    // `du`, which a sweep runs, edits the script in place, and makes it longer.
    writeFileSync(join(dir, "bin", "du"), `#!/bin/sh\nyes 'echo read on; )' | head -40000 > palantarr.sh\necho "0 target"\n`);
    chmodSync(join(dir, "bin", "du"), 0o755);
    const env = { ...process.env };
    delete env.PALANTARR_HOME;
    const ran = spawnSync("bash", ["-c", 'PATH="$PWD/bin:$PATH" exec bash ./palantarr.sh sweep'], { cwd: dir, env, encoding: "utf8" });
    const said = ran.stdout + ran.stderr;
    assert.match(said, /target\/: 0 GB/);
    assert.doesNotMatch(said, /read on|syntax error/);
    assert.equal(ran.status, 0, said);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
