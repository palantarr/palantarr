// What CI's `changes` job says changed since a base: code (anything but
// docs a Rust test doesn't read) and what deploys (the stack checks'
// business on a pull request).
import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import "../lib/own-git.mjs";

const script = resolve(".github/scripts/code-changed.sh");

const MANIFEST = (name, version = "0.1.0") => `[package]\nname = "${name}"\nversion = "${version}"\nedition = "2024"\n`;
// A workspace: a server whose test reads the demo's answers and a page.
const BASE = {
  "Cargo.toml": '[workspace]\nresolver = "3"\nmembers = ["crates/*", "plugins/*"]\n\n[workspace.package]\nversion = "0.1.0"\n',
  "crates/server/Cargo.toml": MANIFEST("server"),
  "crates/server/src/lib.rs": "\n",
  "crates/server/tests/demo.rs": 'const A: &str = include_str!("../../../web/assets/demo/library.json");\nconst B: &str = include_str!("../../../docs/reference.md");\n',
  "web/assets/demo/library.json": "{}\n",
  "docs/reference.md": "\n",
  "plugins/inbox/Cargo.toml": MANIFEST("inbox"),
  "plugins/inbox/src/lib.rs": "\n",
};

/** The script's answer for a commit changing `paths` (names, or name → text). */
function changed(paths, from = (base) => base) {
  const dir = mkdtempSync(join(tmpdir(), "changed-"));
  const git = (...args) => execFileSync("git", ["-C", dir, "-c", "user.name=t", "-c", "user.email=t@example.com", ...args], { encoding: "utf8" });
  const write = (files) => {
    for (const [p, text] of Object.entries(files)) {
      mkdirSync(dirname(join(dir, p)), { recursive: true });
      writeFileSync(join(dir, p), text);
    }
    git("add", "-A");
    git("commit", "-q", "-m", "change");
  };
  try {
    git("init", "-q");
    write(BASE);
    const base = git("rev-parse", "HEAD").trim();
    write(Array.isArray(paths) ? Object.fromEntries(paths.map((p) => [p, p === "rust-toolchain.toml" ? readFileSync("rust-toolchain.toml", "utf8") : "x\n"])) : paths);
    const out = execFileSync("bash", [script, from(base)], { cwd: dir, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] });
    return Object.fromEntries(out.trim().split("\n").map((l) => l.split("=")));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

/** The script's answer for `paths`: what is code, deploys and is Rust's. */
function checks(paths) {
  const { code, deploy, rust } = changed(paths);
  return { code, deploy, rust };
}

test("a release's commit, and one whose base can't be found, is checked whole", () => {
  const whole = (said) => {
    assert.equal(said.crates, "all");
    for (const name of ["full", "code", "rust", "charts", "mobile", "deploy"]) assert.equal(said[name], "true", name);
  };
  whole(changed({ "Cargo.toml": BASE["Cargo.toml"].replace("0.1.0", "0.1.1") }));
  for (const base of ["", "0".repeat(40), "1".repeat(40)]) whole(changed(["docs/a.md"], () => base));
});

test("one plugin changed is that crate's checks, and the comparisons", () => {
  const said = changed(["plugins/inbox/src/lib.rs"]);
  assert.deepEqual([said.crates, said.full, said.charts], ["inbox", "false", "false"]);
  assert.deepEqual(JSON.parse(said.parts), ["rust-lints", "rust-tests-1", "rust-plugins"]);
});

test("a page a Rust test reads is code", () => {
  assert.deepEqual(checks(["docs/reference.md"]), { code: "true", deploy: "false", rust: "true" });
});

test("what deploys alone is compared with the plugins, and no crate is tested", () => {
  const said = changed(["deploy/helm/palantarr/values.yaml"]);
  assert.deepEqual([said.crates, said.parts, said.rust], ["none", '["rust-plugins"]', "true"]);
});

test("main is compared with the last commit that passed there; unknown, with none", () => {
  const dir = mkdtempSync(join(tmpdir(), "last-tested-"));
  const said = (gh) => {
    writeFileSync(join(dir, "gh"), `#!/usr/bin/env bash\n${gh}\n`, { mode: 0o755 });
    const at = dir.replaceAll("\\", "/").replace(/^([A-Z]):/i, (_, d) => `/${d.toLowerCase()}`);
    return execFileSync("bash", ["-c", `PATH="${at}:$PATH" bash .github/scripts/last-tested.sh`], {
      encoding: "utf8", stdio: ["ignore", "pipe", "ignore"], env: { ...process.env, GITHUB_REPOSITORY: "example/example" },
    }).trim();
  };
  try {
    const version = /^version = "([^"]+)"$/m.exec(readFileSync("Cargo.toml", "utf8"))[1];
    const passed = `[[ "$2" == *"branch=main&event=push&status=success"* ]] && echo ${"a".repeat(40)}`;
    const released = `[[ "$2" == repos/example/example/git/ref/tags/v${version} ]] && { echo refs/tags/v${version}; exit; }`;
    assert.equal(said(`${released}\n${passed}`), "a".repeat(40));
    assert.equal(said(`${released}\nexit 1`), "");
    assert.equal(said(`${released}\necho 'not found'`), "");
    // Until its version is out, what's pushed is what a release is made of:
    // one already passed at that version (and wasn't released) narrows none.
    assert.equal(said(`[[ "$2" == */git/ref/tags/* ]] && exit 1\n${passed}`), "");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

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
