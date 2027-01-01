// The images `./palantarr.sh` builds for a stack: each a real one, whatever
// settings are given. A fresh checkout has no .env and gives none.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const REPO = fileURLToPath(new URL("../../../", import.meta.url));

// The list as the script has it when it ends, `dotenv` its settings file
// (none where undefined).
function images(dotenv) {
  const dir = mkdtempSync(join(tmpdir(), "palantarr-images-"));
  try {
    const says = join(dir, "says.sh");
    // The script's own handler as it ends stops what it started: `help` starts nothing.
    writeFileSync(says, `trap() { builtin trap 'printf "image:%s\\n" "\${IMAGES[@]}"' EXIT; }\n`);
    if (dotenv !== undefined) writeFileSync(join(dir, "env"), dotenv);
    const env = Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith("PALANTARR_")));
    const ran = spawnSync("bash", ["./palantarr.sh", "help"], {
      cwd: REPO,
      env: { ...env, BASH_ENV: says.replaceAll("\\", "/"), PALANTARR_ENV_FILE: join(dir, "env").replaceAll("\\", "/") },
      encoding: "utf8",
    });
    const found = [...ran.stdout.matchAll(/^image:(.*)$/gm)].map((m) => m[1]);
    assert.ok(found.includes("server"), ran.stdout + ran.stderr);
    return found;
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

const unreal = (list) => list.filter((i) => !["server", "web"].includes(i) && !existsSync(join(REPO, "plugins", i.replace(/^plugin-/, ""), "Dockerfile")));
const nameless = (list) => list.filter((i) => /^(plugin-)?\s*$/.test(i));

test("with no settings given, every image is a plugin's", () => {
  const list = images();
  assert.deepEqual(nameless(list), []);
  assert.deepEqual(unreal(list), []);
});

test("a plugin given its settings has its image too", () => {
  const without = images();
  // Any plugin the stack runs only where it's given a setting.
  const [plugin, setting] = readdirSync(join(REPO, "plugins"))
    .filter((p) => !without.includes(`plugin-${p}`) && existsSync(join(REPO, "plugins", p, "values.yaml")) && existsSync(join(REPO, "plugins", p, "Dockerfile")))
    .map((p) => [p, readFileSync(join(REPO, "plugins", p, "values.yaml"), "utf8").match(/name: (PALANTARR_[A-Z0-9_]+)/)?.[1]])
    .find(([, name]) => name);
  const list = images(`${setting}=made-up\n`);
  assert.ok(list.includes(`plugin-${plugin}`), `${plugin}: ${list.join(" ")}`);
  assert.deepEqual(nameless(list), []);
  assert.deepEqual(unreal(list), []);
});
