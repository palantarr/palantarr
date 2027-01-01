// What CI's `changes` job says changed since a base: code (anything but
// docs a Rust test doesn't read) and what deploys (the stack checks'
// business on a pull request).
import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import "../lib/own-git.mjs";

const script = resolve(".github/scripts/code-changed.sh");

/** The script's answer for a commit changing `paths`, as { code, deploy }. */
function changed(paths) {
  const dir = mkdtempSync(join(tmpdir(), "changed-"));
  const git = (...args) => execFileSync("git", ["-C", dir, ...args], { encoding: "utf8" });
  try {
    git("init", "-q");
    git("-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-q", "--allow-empty", "-m", "base");
    const base = git("rev-parse", "HEAD").trim();
    for (const p of paths) {
      mkdirSync(dirname(join(dir, p)), { recursive: true });
      writeFileSync(join(dir, p), "x\n");
    }
    git("add", "-A");
    git("-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-q", "-m", "change");
    const out = execFileSync("bash", [script, base], { cwd: dir, encoding: "utf8" });
    return Object.fromEntries(out.trim().split("\n").map((l) => l.split("=")));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

/** The script's answer for `paths`, but its mobile builds (tested apart). */
function checks(paths) {
  const { mobile: _, ...rest } = changed(paths);
  return rest;
}

test("docs alone are neither code nor what deploys", () => {
  assert.deepEqual(checks(["docs/administering/storage.md"]), { code: "false", deploy: "false", rust: "false" });
});

test("code alone isn't what deploys", () => {
  assert.deepEqual(checks(["crates/server/src/lib.rs"]), { code: "true", deploy: "false", rust: "true" });
});

test("the charts, Compose, the image builds and the stack checks deploy", () => {
  for (const p of [
    "deploy/helm/palantarr/values.yaml",
    "compose.auth.yaml",
    ".env.example",
    "docker-bake.hcl",
    "plugins/inbox/Dockerfile",
    "deploy/docker/runtime.Dockerfile",
    ".dockerignore",
    "palantarr.sh",
    ".github/scripts/check-compose-stack.sh",
    ".github/scripts/check-app-login.sh",
    "web/nginx.conf.template",
  ]) {
    const { code, deploy } = changed([p]);
    assert.deepEqual({ code, deploy }, { code: "true", deploy: "true" }, p);
  }
});

test("the web app's own files are code, but not Rust's", () => {
  assert.deepEqual(checks(["web/app.js", "web/lib/host.js", "docs/README.md"]), { code: "true", deploy: "false", rust: "false" });
});

test("the demo's answers are Rust's too: its tests hold them to the plugins", () => {
  assert.deepEqual(checks(["web/app.js", "web/assets/demo/library.json"]), { code: "true", deploy: "false", rust: "true" });
});

test("the mobile apps build only for a change to the app, or its toolchain", () => {
  for (const p of ["desktop/src/lib.rs", "desktop/tauri.conf.json", "Cargo.lock", "rust-toolchain.toml"]) {
    assert.equal(changed([p]).mobile, "true", p);
  }
  for (const p of ["crates/server/src/lib.rs", "web/app.js", "plugins/inbox/src/lib.rs"]) {
    assert.equal(changed([p]).mobile, "false", p);
  }
});
