// palantarr.sh loads and rolls each build the cluster hasn't got
// (lib/images.sh), however the run that built it ended.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const LIB = fileURLToPath(new URL("../lib/images.sh", import.meta.url)).replaceAll("\\", "/");
// With `docker` saying the image here is `id`, whether `script` holds.
// (An argument ends at its first line's on Windows: they're environment.)
const holds = (id, script, A, B, C) =>
  spawnSync("bash", ["-c", `. "${LIB}"; docker() { echo "${id}"; }; ${script}`], { env: { ...process.env, A, B, C } }).status === 0;
const lacks = (id, held, loaded) => holds(id, 'unloaded "$A" "$B" "$C"', "palantarr-web:dev", held, loaded);

const HELD = "docker.io/library/palantarr-web:dev\ndocker.io/library/palantarr-server:dev";

test("a build the cluster was never given is loaded, though it has one of that name", () => {
  // A run cut off between building and loading: the next builds the same.
  assert.ok(lacks("sha256:new", HELD, "palantarr-web:dev:sha256:old"));
  assert.ok(lacks("sha256:new", HELD, ""));
  assert.ok(lacks("sha256:new", HELD, "palantarr-server:dev:sha256:new"));
});

test("a build it has isn't loaded again, unless it's gone from the node", () => {
  assert.ok(!lacks("sha256:new", HELD, "palantarr-web:dev:sha256:new\npalantarr-server:dev:sha256:x"));
  assert.ok(lacks("sha256:new", "docker.io/library/palantarr-server:dev", "palantarr-web:dev:sha256:new"));
  assert.ok(lacks("sha256:new", "docker.io/library/palantarr-web:dev2", "palantarr-web:dev:sha256:new"));
});

test("a deployment on another build is told, a new one isn't", () => {
  const notes = "palantarr-web sha256:old\npalantarr-server sha256:new\npalantarr-new ";
  const other = (name) => holds("", 'runs_another "$A" "$B" "$C"', name, "sha256:new", notes);
  assert.ok(other("palantarr-web"));
  assert.ok(!other("palantarr-server"));
  assert.ok(!other("palantarr-new"));
  assert.ok(!other("palantarr-absent"));
});
