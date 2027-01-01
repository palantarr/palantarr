// A running cluster on a full Docker disk has a status of its own, which
// minikube also exits non-zero for: a deploy took it for a stopped one, did
// nothing and said it was done.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import { fileURLToPath } from "node:url";

const REPO = fileURLToPath(new URL("../../../", import.meta.url));

/** What `reload` of a target there isn't says, on a cluster in this state: past the check, that there's none. */
function reloaded(host, apiserver) {
  const bin = mkdtempSync(join(tmpdir(), "palantarr-cluster-"));
  try {
    const tool = (name, body) => {
      writeFileSync(join(bin, name), `#!/usr/bin/env bash\n${body}\n`);
      chmodSync(join(bin, name), 0o755);
    };
    tool("minikube", `echo "${host} ${apiserver}"; [ "${host} ${apiserver}" = "Running Running" ]`);
    for (const name of ["docker", "kubectl"]) tool(name, "exit 0");
    const env = { ...process.env, TMPDIR: bin.replaceAll("\\", "/") };
    const path = Object.keys(env).find((k) => k.toUpperCase() === "PATH");
    env[path] = bin + delimiter + env[path];
    const { stdout, stderr } = spawnSync("bash", ["./palantarr.sh", "reload", "no-such"], { cwd: REPO, env, encoding: "utf8" });
    return stdout + stderr;
  } finally {
    rmSync(bin, { recursive: true, force: true });
  }
}

test("a cluster on a full disk is running, and the disk is named", () => {
  const said = reloaded("InsufficientStorage", "Running");
  assert.match(said, /disk is full/);
  assert.match(said, /unknown reload target/);
});

test("a running cluster is running, a stopped one isn't", () => {
  const running = reloaded("Running", "Running");
  assert.match(running, /unknown reload target/);
  assert.doesNotMatch(running, /disk is full/);
  assert.match(reloaded("Stopped", "Stopped"), /isn't running/);
});
