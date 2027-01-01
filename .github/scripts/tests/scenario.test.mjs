// What a scenario or a live test makes in Docker goes when it ends. Images
// kept their build's cache past Docker's limit for it (it counts none that
// an image shares), until the disk was full.
import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const REPO = fileURLToPath(new URL("../../../", import.meta.url));
const BUILT = ["ghcr.io/palantarr/images/palantarr-web:own-managers", "ghcr.io/palantarr/images/palantarr-plugin-shelf:own-managers"];

/** `./palantarr.sh own-managers <args>` with a Docker that only says what it
 *  was asked, and a run.sh that ends with `status`. */
function played(args = [], { status = 0, bake = 0, tag } = {}) {
  const dir = mkdtempSync(join(tmpdir(), "palantarr-scenario-"));
  const script = (path, text) => writeFileSync(join(dir, path), `#!/usr/bin/env bash\n${text}\n`, { mode: 0o755 });
  try {
    for (const f of ["palantarr.sh", "rust-toolchain.toml", ".github/scripts", "registry/index.yaml"]) cpSync(join(REPO, f), join(dir, f), { recursive: true });
    for (const d of ["bin", "tests/e2e/own-managers"]) mkdirSync(join(dir, d), { recursive: true });
    writeFileSync(join(dir, "tests/e2e/own-managers/images"), "web plugin-shelf\n");
    script("tests/e2e/own-managers/run.sh", `echo "run $*" >>"$ASKED"; exit ${status}`);
    script("bin/docker", `echo "docker $*" >>"$ASKED"; [ "$1" != buildx ] || exit ${bake}`);
    const env = { ...process.env, ASKED: join(dir, "asked").replaceAll("\\", "/") };
    delete env.PALANTARR_HOME;
    delete env.PALANTARR_TAG;
    if (tag) env.PALANTARR_TAG = tag;
    const ran = spawnSync("bash", ["-c", 'PATH="$PWD/bin:$PATH" exec bash ./palantarr.sh own-managers "$@"', "_", ...args], { cwd: dir, env, encoding: "utf8" });
    assert.equal(ran.error, undefined);
    const asked = readFileSync(join(dir, "asked"), "utf8").trim().split("\n");
    return { status: ran.status, said: ran.stdout + ran.stderr, removed: asked.filter((l) => l.startsWith("docker rmi")), ran: asked.filter((l) => l.startsWith("run")) };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test("a scenario's images go when it ends, passed or failed", () => {
  for (const status of [0, 3]) {
    const p = played([], { status });
    assert.equal(p.status, status, p.said);
    assert.equal(p.ran.length, 1);
    assert.deepEqual(p.removed, [`docker rmi ${BUILT.join(" ")}`]);
  }
});

test("those of a build that failed go too", () => {
  const p = played([], { bake: 1 });
  assert.notEqual(p.status, 0);
  assert.deepEqual(p.ran, []);
  assert.equal(p.removed.length, 1);
});

test("--keep keeps them, and says how to remove them", () => {
  const p = played(["--keep"], { status: 3 });
  assert.equal(p.status, 3);
  assert.deepEqual(p.removed, []);
  assert.ok(p.said.includes(`docker rmi ${BUILT.join(" ")}`), p.said);
});

test("images it was given, by their tag, stay", () => {
  assert.deepEqual(played([], { tag: "main" }).removed, []);
});

test("a container a test removes takes its unnamed volumes with it", () => {
  const files = execFileSync("git", ["-C", REPO, "ls-files", "*.sh", "*.rs"], { encoding: "utf8" }).trim().split("\n");
  const without = files.flatMap((f) => {
    let text;
    try {
      text = readFileSync(join(REPO, f), "utf8");
    } catch {
      return []; // deleted, not committed yet
    }
    return [...text.matchAll(/^(?!\s*\/\/).*(?:docker rm|"docker"\)\.args\(\["rm",) ?"?(-\w+).*$/gm)].filter((m) => !m[1].includes("v")).map((m) => `${f}: ${m[0].trim()}`);
  });
  assert.deepEqual(without, []);
});
