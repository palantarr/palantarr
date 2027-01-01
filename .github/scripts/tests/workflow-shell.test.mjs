// A workflow's shell never has an expression pasted into it: inputs, event
// fields, secrets and the rest reach a `run:` through `env:` (or the
// runner's own GITHUB_* variables), where the shell sees a value, not code
// (and a secret isn't in the script's text). Not only what an attacker
// sets: a value trusted today needn't stay so.
import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const EXPRESSION = /\$\{\{/;

/** Each `run:` script in a workflow, with the line it starts on. */
export function runScripts(yaml) {
  const lines = yaml.split("\n");
  const scripts = [];
  for (let i = 0; i < lines.length; i++) {
    const m = lines[i].match(/^(\s*)(- )?run:\s*(.*)$/);
    if (!m) continue;
    // The key's own column: a step's other keys line up with it.
    const indent = m[1].length + (m[2] ? 2 : 0);
    let body = m[3].trim() === "|" || m[3].trim() === ">" ? "" : m[3];
    let j = i + 1;
    for (; j < lines.length; j++) {
      const l = lines[j];
      if (l.trim() !== "" && l.search(/\S/) <= indent) break;
      body += "\n" + l;
    }
    scripts.push({ line: i + 1, body });
    i = j - 1;
  }
  return scripts;
}

test("a run script is read whole, and only it", () => {
  const yaml = "steps:\n  - run: |\n      echo ${{ inputs.x }}\n    env:\n      X: ${{ inputs.x }}\n  - run: echo hi\n";
  assert.deepEqual(runScripts(yaml).map((s) => s.body.trim()), ["echo ${{ inputs.x }}", "echo hi"]);
});

test("no workflow pastes an expression into a shell", () => {
  const dir = ".github/workflows";
  const bad = [];
  for (const f of fs.readdirSync(dir).filter((f) => /\.ya?ml$/.test(f))) {
    for (const s of runScripts(fs.readFileSync(path.join(dir, f), "utf8"))) {
      if (EXPRESSION.test(s.body)) bad.push(`${f}:${s.line}`);
    }
  }
  assert.deepEqual(bad, []);
});

test("a lifted repository's images are handed a login only where there is one", () => {
  const script = runScripts(fs.readFileSync(".github/workflows/lifted.yml", "utf8")).find((s) => s.body.includes("check.sh images")).body.replace(/^\|/, "");
  const at = fs.mkdtempSync(path.join(os.tmpdir(), "palantarr-login-"));
  try {
    fs.writeFileSync(path.join(at, "check.sh"), 'echo "$1 with ${PALANTARR_GITCONFIG:-none}"\n');
    const home = at.replaceAll("\\", "/");
    // No commit before it, as on a repository's first push.
    const said = () => execFileSync("bash", ["-e", "-c", `export HOME="${home}"\ngit() { return 1; }\n${script}`], { cwd: at, encoding: "utf8", env: { ...process.env, BASE: "0".repeat(40), PALANTARR_GITCONFIG: "" } }).trim();
    assert.equal(said(), "images with none");
    fs.writeFileSync(path.join(at, ".gitconfig"), "");
    assert.equal(said(), `images with ${home}/.gitconfig`);
  } finally {
    fs.rmSync(at, { recursive: true, force: true });
  }
});
