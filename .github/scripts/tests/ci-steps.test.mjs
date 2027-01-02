// CI's checks (ci.sh): what builds for what, and each step says how long
// it took.
import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ci = readFileSync(new URL("../ci.sh", import.meta.url), "utf8");
const part = (name) => ci.slice(ci.indexOf(`\n${name}() {`), ci.indexOf("\n}\n", ci.indexOf(`\n${name}() {`)));

test("the in-process host's tests are a part of their own, and the coverage build makes nothing twice", () => {
  assert.match(part("rust_hosted"), /\$\(hosted_only\)/);
  assert.doesNotMatch(part("rust_tests"), /step cargo/, "crap.sh begins by clearing what's built");
});

test("what compares files across the repository runs whatever changed", () => {
  const always = part("rust_plugins").split("\n").filter((l) => /^  step /.test(l)).join("\n");
  for (const check of ["cargo build --locked --bins", "check registry/index.yaml", "registry-index.mjs", "plugin-files.mjs", "demo-files.mjs", "fields-agree.mjs", "plugin-docs.mjs", "conformance.sh"]) {
    assert.ok(always.includes(check), check);
  }
  assert.doesNotMatch(always, /PALANTARR_CRATES/);
});

test("with some crates chosen, cargo is asked for those alone", () => {
  const lib = fileURLToPath(new URL("../lib/step.sh", import.meta.url)).replaceAll("\\", "/");
  const said = (crates, run) => execFileSync("bash", ["-euo", "pipefail", "-c", `. "${lib}"; ${run}`], { encoding: "utf8", env: { ...process.env, PALANTARR_CRATES: crates } }).trim().split(/\s+/).join(" ");
  assert.equal(said("", "checked -p a -p b"), "-p a -p b");
  assert.equal(said("all", "checked a b"), "-p a -p b");
  assert.equal(said("b c", "checked -p a -p b"), "-p b");
  assert.equal(said("none", "checked -p a -p b"), "");
  assert.equal(said("palantarr-xml", "usual_members"), "-p palantarr-xml");
  assert.equal(said("palantarr-xml", "usual_members 2"), "");
  assert.equal(said("none", 'step_for "" echo ran'), "");
  assert.match(said("none", 'step_for "-p a" echo ran'), /ran/);
  assert.equal(said("palantarr-xml", "hosted_only"), "");
});

test("every step is timed", () => {
  const lib = readFileSync(new URL("../lib/step.sh", import.meta.url), "utf8");
  const step = lib.slice(lib.indexOf("step() {"), lib.indexOf("\n}\n", lib.indexOf("step() {")));
  assert.match(step, /SECONDS/);
});

test("the tests of plugins hosted as components are found by their files, whichever a repository has", () => {
  const lib = fileURLToPath(new URL("../lib/step.sh", import.meta.url)).replaceAll("\\", "/");
  const at = mkdtempSync(join(tmpdir(), "palantarr-hosted-"));
  const file = (path, text) => { mkdirSync(join(at, dirname(path)), { recursive: true }); writeFileSync(join(at, path), text); };
  const found = () => execFileSync("bash", ["-euo", "pipefail", "-c", `. "${lib}"; hosted_only`], { cwd: at, encoding: "utf8" }).trim().split(/\s+/).join(" ");
  try {
    file("tests/a/tests/contract.rs", "//! Any build's.\n");
    assert.equal(found(), "");
    file("tests/a/tests/wasm_host.rs", '//! One.\n#![cfg(feature = "plugin-host")]\n');
    assert.equal(found(), "--test wasm_host");
    file("tests/b/tests/wasm_host.rs", '#![cfg(feature = "plugin-host")]\n');
    file("tests/b/tests/device_sync.rs", '#![cfg(feature = "plugin-host")]\n');
    assert.equal(found(), "--test device_sync --test wasm_host");
  } finally {
    rmSync(at, { recursive: true, force: true });
  }
  for (const script of ["ci.sh", "lifted.sh"]) {
    const text = readFileSync(new URL(`../${script}`, import.meta.url), "utf8");
    assert.doesNotMatch(text, /--features plugin-host --test/, `${script} names no test`);
  }
});

test("what a lifted repository builds of palantarr's alone is built alone here too", () => {
  const lifted = readFileSync(new URL("../lifted.sh", import.meta.url), "utf8");
  const tools = [...lifted.matchAll(/palantarr_tools -p (\S+)/g)].map((m) => m[1]);
  assert.ok(tools.length > 0);
  for (const tool of tools) assert.ok(part("rust_lints").includes(`cargo clippy --locked -p ${tool} --bins `), tool);
});
