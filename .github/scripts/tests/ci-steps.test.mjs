// CI's checks (ci.sh): one instrumented build serves the Rust tests, and
// each step says how long it took.
import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ci = readFileSync(new URL("../ci.sh", import.meta.url), "utf8");
const rust = ci.slice(ci.indexOf("\nrust() {"), ci.indexOf("\n}\n", ci.indexOf("\nrust() {")));

test("the in-process host's test builds in the coverage build, not one of its own", () => {
  const env = rust.indexOf("cargo llvm-cov show-env");
  const wasmHost = rust.indexOf("$(hosted_only)");
  assert.ok(env > 0 && wasmHost > 0, "both in the rust job");
  assert.ok(wasmHost > env, "after show-env");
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
  for (const tool of tools) assert.ok(rust.includes(`cargo clippy --locked -p ${tool} --bins `), tool);
});
