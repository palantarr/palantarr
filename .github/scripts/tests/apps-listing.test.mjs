// A release's listing of its apps, which a server fetches them by. Run with
// `node --test .github/scripts/tests/*.test.mjs`.
import { test } from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";

import { listing } from "../apps-listing.mjs";
import { jobs } from "../lib/workflow.mjs";

/** `listing` of a folder holding `files` (path to contents). */
async function of(files) {
  const dir = mkdtempSync(join(tmpdir(), "palantarr-apps-listing-"));
  try {
    for (const [path, text] of Object.entries(files)) {
      mkdirSync(dirname(join(dir, path)), { recursive: true });
      writeFileSync(join(dir, path), text);
    }
    return await listing("1.2.0", dir);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

// The names the build gives them, in the folders they're downloaded into.
const BUILT = {
  "app-android/palantarr_1.2.0_arm64.apk": "phone",
  "app-linux/palantarr-x86_64.AppImage": "deck",
  "app-windows-latest/nsis/palantarr_1.2.0_x64-setup.exe": "pc",
  "app-windows-latest/msi/palantarr_1.2.0_x64_en-US.msi": "pc too",
  "app-macos-latest/dmg/palantarr_1.2.0_aarch64.dmg": "mac",
};

test("every client's file is listed, with its size and SHA-256", async () => {
  const { listing: said, missing } = await of(BUILT);
  assert.deepEqual([said.version, missing], ["1.2.0", []]);
  assert.deepEqual(Object.entries(said.clients).map(([client, c]) => [client, c.file, c.arch]), [
    ["android", "palantarr_1.2.0_arm64.apk", "arm64"],
    ["linux", "palantarr-x86_64.AppImage", "x86_64"],
    ["windows", "palantarr_1.2.0_x64-setup.exe", "x86_64"],
    ["macos", "palantarr_1.2.0_aarch64.dmg", "arm64"],
  ]);
  assert.deepEqual([said.clients.android.size, said.clients.android.sha256], [5, createHash("sha256").update("phone").digest("hex")]);
});

test("one that wasn't built is said, and the others listed; none, or two for one, is refused", async () => {
  const { "app-linux/palantarr-x86_64.AppImage": _, ...rest } = BUILT;
  const { listing: said, missing } = await of(rest);
  assert.deepEqual([Object.keys(said.clients), missing], [["android", "windows", "macos"], ["linux"]]);
  await assert.rejects(of({ "notes.txt": "x" }), /no app/);
  await assert.rejects(of({ "a/x.apk": "x", "b/y.apk": "y" }), /more than one file for android/);
});

test("the release signs its listing, and attaches it only after the apps it names", () => {
  const { "release-apps-listing": job } = jobs(readFileSync(".github/workflows/ci.yml", "utf8").replaceAll("\r", ""));
  assert.deepEqual([job.needs, job.writes.sort()], [["release-apps"], ["contents", "id-token"]]);
  const at = (what) => { const i = job.text.indexOf(what); assert.ok(i >= 0, what); return i; };
  assert.ok(at("signed-version.sh") < at("apps-listing.mjs"), "only a release's tag is signed for");
  assert.ok(at("apps-listing.mjs") < at("cosign sign-blob"));
  assert.ok(at("cosign sign-blob") < at('palantarr-clients.json palantarr-clients.json.sigstore.json --clobber'));
});
