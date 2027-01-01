// `./palantarr.sh apps` gathers the app files built, and those given, into
// the folder offered at /get/.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const REPO = fileURLToPath(new URL("../../../", import.meta.url));

/** A checkout with the files in `built`, for as long as `use` takes. */
function checkout(built, use) {
  const dir = mkdtempSync(join(tmpdir(), "palantarr-apps-"));
  try {
    for (const f of ["palantarr.sh", "Cargo.toml", ".github/scripts", "registry/index.yaml"]) cpSync(join(REPO, f), join(dir, f), { recursive: true });
    cpSync(join(REPO, "plugins/library/values.yaml"), join(dir, "plugins/library/values.yaml"));
    for (const [path, text] of Object.entries(built)) {
      mkdirSync(join(dir, path, ".."), { recursive: true });
      writeFileSync(join(dir, path), text);
    }
    const env = { ...process.env };
    for (const name of ["PALANTARR_APPS", "PALANTARR_HOME"]) delete env[name];
    use(dir, (...args) => spawnSync("bash", ["./palantarr.sh", "apps", ...args], { cwd: dir, env, encoding: "utf8" }));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

const APK = "desktop/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk";
const APPIMAGE = "desktop/gen/linux/palantarr-x86_64.AppImage";

test("what's built is gathered by version, in place of the last, beside what's given", () => {
  const built = { [APK]: "new phone", [APPIMAGE]: "deck", "apps/palantarr_0.0.9_arm64.apk": "old phone", "from pc/palantarr 1_x64.msi": "pc" };
  checkout(built, (dir, apps) => {
    const { status, stdout, stderr } = apps("from pc/palantarr 1_x64.msi");
    assert.equal(status, 0, stdout + stderr);
    const version = readFileSync(join(REPO, "Cargo.toml"), "utf8").match(/^version = "(.*)"/m)[1];
    assert.deepEqual(readdirSync(join(dir, "apps")).sort(), [`palantarr_${version}_arm64.apk`, `palantarr_${version}_x86_64.AppImage`, "palantarr_1_x64.msi"].sort());
    assert.equal(readFileSync(join(dir, "apps", `palantarr_${version}_arm64.apk`), "utf8"), "new phone");
    assert.equal(apps().status, 0, "and again");
  });
});

test("one built before the one offered doesn't take its place, and that's said", () => {
  const version = readFileSync(join(REPO, "Cargo.toml"), "utf8").match(/^version = "(.*)"/m)[1];
  const offered = `apps/palantarr_${version}_arm64.apk`;
  checkout({ [APK]: "last week's", [offered]: "today's" }, (dir, apps) => {
    const then = new Date(Date.now() - 7 * 24 * 3600_000);
    utimesSync(join(dir, APK), then, then);
    const { status, stderr } = apps();
    assert.equal(status, 0, stderr);
    assert.match(stderr, /kept .*_arm64\.apk.*\.\/palantarr\.sh android --release/);
    assert.equal(readFileSync(join(dir, offered), "utf8"), "today's");
    writeFileSync(join(dir, APK), "newer still");
    assert.equal(apps().status, 0);
    assert.equal(readFileSync(join(dir, offered), "utf8"), "newer still");
  });
});

test("one not built is said, with how to build it; none at all, or not an app file, fails", () => {
  checkout({ [APPIMAGE]: "deck" }, (_, apps) => {
    const { status, stderr } = apps();
    assert.equal(status, 0, stderr);
    assert.match(stderr, /no Android app: \.\/palantarr\.sh android --release/);
    assert.match(apps("Cargo.toml").stderr, /isn't an app file/);
  });
  checkout({}, (_, apps) => assert.notEqual(apps().status, 0));
});
