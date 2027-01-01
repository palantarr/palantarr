// plugins.sh reads which plugins the dev stack releases on its own, and its
// demos, from each plugin's values.yaml; palantarr.sh lists none by name.
import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const SCRIPT = fileURLToPath(new URL("../plugins.sh", import.meta.url));

/** A tree with plugins `films` (released), `demo-zines` (a demo) and
 *  `shelf`, and `palantarr.sh` as given. */
function tree(dev) {
  const dir = mkdtempSync(join(tmpdir(), "plugins-sh-"));
  mkdirSync(join(dir, ".github", "scripts"), { recursive: true });
  copyFileSync(SCRIPT, join(dir, ".github", "scripts", "plugins.sh"));
  const plugin = (id, marker) => {
    mkdirSync(join(dir, "plugins", id), { recursive: true });
    writeFileSync(join(dir, "plugins", id, "Dockerfile"), "FROM scratch\n");
    const values = `image:\n  repository: ${id}\n\nenv: []\n`;
    writeFileSync(join(dir, "plugins", id, "values.yaml"), marker ? `${values}\n# palantarr.sh's dev stack:\n# devStack: ${marker}\n` : values);
  };
  plugin("films", "released");
  plugin("demo-zines", "demo");
  plugin("shelf", null);
  writeFileSync(join(dir, "docker-bake.hcl"), 'variable "PLUGINS" {\n  default = ["demo-zines", "films", "shelf"]\n}\n');
  writeFileSync(join(dir, "palantarr.sh"), dev);
  return dir;
}

const run = (dir, what) => spawnSync("bash", [join(dir, ".github", "scripts", "plugins.sh"), what], { encoding: "utf8" });

test("the released plugins and the demos are those their values.yaml marks", () => {
  const dir = tree('mapfile -t RELEASED < <(bash .github/scripts/plugins.sh released)\n');
  assert.equal(execFileSync("bash", [join(dir, ".github", "scripts", "plugins.sh"), "released"], { encoding: "utf8" }).replace(/\r/g, ""), "films\n");
  assert.equal(run(dir, "demos").stdout.replace(/\r/g, ""), "demo-zines\n");
  const ok = run(dir, "check");
  assert.equal(ok.status, 0, ok.stdout + ok.stderr);
});

test("a plugin's id in one of palantarr.sh's lists fails the check", () => {
  const dir = tree("RELEASED=(films)\nDEMOS=(\"demo-zines\" other)\nIMAGES=(server web)\n");
  const got = run(dir, "check");
  assert.equal(got.status, 1);
  assert.match(got.stdout, /palantarr\.sh:1: films/);
  assert.match(got.stdout, /palantarr\.sh:2: demo-zines/);
  assert.doesNotMatch(got.stdout, /palantarr\.sh:3/);
});

test("a plugin built as a Wasm component is a cdylib; one running a process is named", () => {
  const dir = tree("");
  const crate = (id, lib, src) => {
    writeFileSync(join(dir, "plugins", id, "Cargo.toml"), `[package]\nname = "${id}"\n${lib}`);
    mkdirSync(join(dir, "plugins", id, "src"), { recursive: true });
    writeFileSync(join(dir, "plugins", id, "src", "lib.rs"), src);
  };
  crate("films", '[lib]\ncrate-type = ["cdylib", "rlib"]\n', "pub fn f() {}\n");
  crate("shelf", "# No `cdylib`: it runs a process.\n", 'fn r() { std::process::Command::new("x"); }\n');
  assert.equal(run(dir, "wasm").stdout.replace(/\r/g, ""), "films\n");
  assert.equal(run(dir, "processes").stdout.replace(/\r/g, ""), "shelf\n");
});

test("a process run only natively, in a file that says so, leaves a plugin hostable", () => {
  const dir = tree("");
  const src = (id, files) => {
    writeFileSync(join(dir, "plugins", id, "Cargo.toml"), `[package]\nname = "${id}"\n[lib]\ncrate-type = ["cdylib", "rlib"]\n`);
    mkdirSync(join(dir, "plugins", id, "src"), { recursive: true });
    for (const [name, text] of Object.entries(files)) writeFileSync(join(dir, "plugins", id, "src", name), text);
  };
  const native = '//! Here only.\n#![cfg(not(target_arch = "wasm32"))]\nfn r() { std::process::Command::new("x"); }\n';
  src("films", { "lib.rs": "mod native;\n", "native.rs": native });
  src("shelf", { "lib.rs": "mod native;\n", "native.rs": native.replace("#![cfg", "// #![cfg") });
  src("demo-zines", { "lib.rs": '#[cfg(not(target_arch = "wasm32"))]\nfn r() { std::process::Command::new("x"); }\n' });
  assert.equal(run(dir, "processes").stdout.replace(/\r/g, ""), "demo-zines\nshelf\n");
});
