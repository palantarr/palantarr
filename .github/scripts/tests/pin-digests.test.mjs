// A release's compose file names each image by the digest its tag had.
import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { named, pin, pinChart, pinIndex, withReleased } from "../pin-digests.mjs";

const TAG = "${PALANTARR_TAG:?set PALANTARR_TAG in .env}";
const compose = `services:
  server:
    image: \${PALANTARR_SERVER_IMAGE:-ghcr.io/o/palantarr-server-wasm}:${TAG}
  web:
    image: ghcr.io/o/palantarr-web:${TAG}
    environment:
      X: "image: not-an-image"
`;
const digest = (ref) => `sha256:${(ref.includes("web") ? "b" : ref.includes("wasm") ? "a" : "c").repeat(64)}`;

test("each image is pinned to its tag's digest", () => {
  const asked = [];
  const out = pin(compose, "1.2.0", (ref) => (asked.push(ref), digest(ref)));
  assert.deepEqual(asked, ["ghcr.io/o/palantarr-server-wasm:1.2.0", "ghcr.io/o/palantarr-web:1.2.0"]);
  assert.match(out, /image: ghcr\.io\/o\/palantarr-web@sha256:b{64}\n/);
  assert.match(out, /X: "image: not-an-image"/);
  assert.doesNotMatch(out, /PALANTARR_TAG/);
});

test("the server image stays a choice, its default pinned", () => {
  const out = pin(compose, "1.2.0", digest);
  assert.match(out, /image: \$\{PALANTARR_SERVER_IMAGE:-ghcr\.io\/o\/palantarr-server-wasm@sha256:a{64}\}\n/);
});

test("the .env's other server image is pinned too", () => {
  const env = "# PALANTARR_SERVER_IMAGE=ghcr.io/o/palantarr-server\nPALANTARR_TAG=main\n";
  const out = pin(env, "1.2.0", digest);
  assert.match(out, /^# PALANTARR_SERVER_IMAGE=ghcr\.io\/o\/palantarr-server@sha256:c{64}\n/);
  assert.match(out, /\nPALANTARR_TAG=1\.2\.0\n/);
});

test("an image without a digest stops the release", () => {
  assert.throws(() => pin(compose, "1.2.0", () => ""), /palantarr-server-wasm:1\.2\.0/);
  assert.throws(() => pinChart(values, "ghcr.io/o", ["web"], "1.2.0", () => ""), /palantarr-web:1\.2\.0/);
});

const values = `image:
  registry: ghcr.io/o
  tag: ""
  digests: {}
  pullPolicy: IfNotPresent
`;

test("a chart's images are pinned by name, in its values", () => {
  const asked = [];
  const out = pinChart(values, "ghcr.io/o", ["server", "web"], "1.2.0", (ref) => (asked.push(ref), digest(ref)));
  assert.deepEqual(asked, ["ghcr.io/o/palantarr-server:1.2.0", "ghcr.io/o/palantarr-web:1.2.0"]);
  assert.equal(
    out,
    `image:
  registry: ghcr.io/o
  tag: ""
  digests:
    palantarr-server: sha256:${"c".repeat(64)}
    palantarr-web: sha256:${"b".repeat(64)}
  pullPolicy: IfNotPresent
`,
  );
});

test("a chart without a place for digests stops the release", () => {
  assert.throws(() => pinChart("image: {}\n", "ghcr.io/o", ["web"], "1.2.0", digest), /digests: \{\}/);
});

const index = `# Images are tagged \`main\` until releases exist.
version: 1
signer:
  issuer: https://token.actions.githubusercontent.com
  identity: https://github.com/o/palantarr/.github/workflows/images.yml@refs/{heads/main,tags/v*}
plugins:
  - id: library
    source: https://github.com/o/palantarr/tree/main/plugins/library
    docs: https://github.com/o/palantarr/blob/main/plugins/library/docs/README.md
    versions:
      - version: main
        image: ghcr.io/o/palantarr-plugin-library:main
        values: https://raw.githubusercontent.com/o/palantarr/main/plugins/library/values.yaml
        wasm: ghcr.io/o/palantarr-plugin-library-wasm:main
  - id: planned
    status: planned
`;

test("a release's index names its own artifacts, by digest, and its own files", () => {
  const asked = [];
  const out = pinIndex(index, "1.2.0", (ref, kind) => (asked.push(`${kind} ${ref}`), digest(ref)));
  assert.deepEqual(asked, [
    "image ghcr.io/o/palantarr-plugin-library:1.2.0",
    "wasm ghcr.io/o/palantarr-plugin-library-wasm:1.2.0",
  ]);
  assert.match(out, /\n {8}image: ghcr\.io\/o\/palantarr-plugin-library@sha256:c{64}\n/);
  assert.match(out, /\n {8}wasm: ghcr\.io\/o\/palantarr-plugin-library-wasm@sha256:a{64}\n/);
  assert.match(out, /values: https:\/\/raw\.githubusercontent\.com\/o\/palantarr\/v1\.2\.0\/plugins\/library\/values\.yaml/);
  assert.match(out, /source: https:\/\/github\.com\/o\/palantarr\/tree\/v1\.2\.0\/plugins\/library\n/);
  assert.match(out, /docs: https:\/\/github\.com\/o\/palantarr\/blob\/v1\.2\.0\/plugins/);
  // The signer is the workflow's, on main or a tag, as it was.
  assert.match(out, /@refs\/\{heads\/main,tags\/v\*\}/);
  assert.doesNotMatch(out, /:main\n/);
  // Its signatures bind the release's version, as the index then says.
  assert.match(out, /\n {6}- version: 1\.2\.0\n/);
  assert.doesNotMatch(out, /version: main/);
});

const signer = `      issuer: https://token.actions.githubusercontent.com
      identity: https://github.com/o/palantarr/.github/workflows/images.yml@*
      source_repository: https://github.com/o/palantarr-shelves
`;
const naming = `${index}registries:
  - url: https://raw.githubusercontent.com/o/palantarr-shelves/main/registry/index.yaml
    signer:
${signer}`;
const theirs = `version: 1
signer:
  issuer: https://elsewhere.example
  identity: theirs
plugins:
  - id: shelf
    icon: icons/shelf.svg
    screenshots:
      - src: screenshots/shelf.png
        caption: A shelf
    versions:
      - version: 0.3.0
        image: ghcr.io/o/shelves/palantarr-plugin-shelf@sha256:${"d".repeat(64)}
`;
const release = (text) => async (repository) => {
  assert.equal(repository, "o/palantarr-shelves");
  return { tag: "v0.3.0", index: text };
};

test("a release's index takes in what the registries it names released last, each plugin by digest, held to its registry's signer", async () => {
  const out = await withReleased(pinIndex(naming, "1.2.0", digest), release(theirs));
  assert.doesNotMatch(out, /^registries:|elsewhere\.example/m, "the signer named here, whatever theirs says");
  assert.ok(out.includes(`  - id: planned
    status: planned
  - id: shelf
    signer:
${signer}    icon: https://raw.githubusercontent.com/o/palantarr-shelves/v0.3.0/registry/icons/shelf.svg
    screenshots:
      - src: https://raw.githubusercontent.com/o/palantarr-shelves/v0.3.0/registry/screenshots/shelf.png
        caption: A shelf
    versions:
      - version: 0.3.0
        image: ghcr.io/o/shelves/palantarr-plugin-shelf@sha256:${"d".repeat(64)}
`), out);
  assert.equal(await withReleased(pinIndex(index, "1.2.0", digest), assert.fail), pinIndex(index, "1.2.0", digest), "one that names none is as it was");
});

test("a named registry's release that isn't by digest, lists a plugin twice or names its own signer stops the release", async () => {
  const pinned = pinIndex(naming, "1.2.0", digest);
  const refused = (text, why) => assert.rejects(withReleased(pinned, release(text)), why);
  await refused(theirs.replace(/@sha256:d+/, ":main"), /shelf isn't by digest: .*:main/);
  await refused(theirs.replace("id: shelf", "id: library"), /library is listed already/);
  await refused(theirs.replace("    icon:", "    signer:\n      issuer: https://x.example\n    icon:"), /shelf names a signer of its own/);
  await refused("version: 1\nplugins: []\n", /lists no plugin/);
  await assert.rejects(withReleased(pinned, async () => { throw new Error("no release"); }), /no release/);
  assert.throws(() => named(naming.replace("/main/registry", "/side/registry")), /on main/);
});

test("an artifact without a digest stops the release, as does an index with none", () => {
  assert.throws(() => pinIndex(index, "1.2.0", () => ""), /palantarr-plugin-library:1\.2\.0/);
  assert.throws(() => pinIndex("version: 1\nplugins: []\n", "1.2.0", digest), /no `:main` artifact/);
});

test("the release's own index is pinned before the images that carry it are built, by the version for those", () => {
  const carrying = JSON.parse(execFileSync("bash", [".github/scripts/plugins.sh", "matrix-stamped"], { encoding: "utf8" }));
  assert.ok(carrying.includes("plugin-registry"), `${carrying}`);
  const unbuilt = carrying.map((c) => `/palantarr-${c}:1.2.0`);
  // As the registry answers then: nothing for an image not pushed yet.
  const pushed = (ref) => (unbuilt.some((u) => ref.endsWith(u)) ? "" : digest(ref));
  const out = pinIndex(readFileSync("registry/index.yaml", "utf8"), "1.2.0", pushed, carrying);
  const loose = [...out.matchAll(/^\s+(?:image|wasm): (\S+)$/gm)].map((m) => m[1]).filter((a) => !/@sha256:[0-9a-f]{64}$/.test(a));
  assert.deepEqual(loose, ["ghcr.io/palantarr/images/palantarr-plugin-registry:1.2.0"]);
});
