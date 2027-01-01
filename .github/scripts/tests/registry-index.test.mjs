// The registry index says what each plugin is for and offers, as its manifest
// does.
import { test } from "node:test";
import assert from "node:assert/strict";
import { artifacts, fill, hostable, maturity, unlisted } from "../registry-index.mjs";

const index = `plugins:
  - id: fetcher
    name: Fetcher
    description: Fetches.
    kind: integration
    status: tested-deployed
    icon: icons/download.svg
    uses: [stale]
    contract: v1
  - id: shelf
    name: Shelf
    description: Holds.
    kind: native
    status: tested-deployed
    icon: icons/shelf.svg
    media_types: [book]
    contract: v1
`;

const manifests = {
  fetcher: {
    uses: ["downloader"],
    offers: [{ capability: "download.submit" }, { capability: "queue" }, { capability: "queue", tags: ["x"] }],
  },
  shelf: { media_types: [{ id: "book" }, { id: "audiobook" }], uses: ["manager"], offers: [{ capability: "library" }, { capability: "search" }] },
};

test("each plugin's uses and offers come from its manifest", () => {
  const out = fill(index, manifests);
  assert.match(out, /icon: icons\/download.svg\n    uses: \[downloader\]\n    offers: \[download.submit, queue\]\n    contract: v1/);
  assert.doesNotMatch(out, /stale/);
});

test("media types stay as written", () => {
  assert.match(fill(index, manifests), /icon: icons\/shelf.svg\n    uses: \[manager\]\n    offers: \[library, search\]\n    media_types: \[book\]\n/);
});

test("what a plugin can't do without comes from its manifest", () => {
  const needing = { ...manifests, fetcher: { ...manifests.fetcher, requires: ["programs", "personal"] } };
  const out = fill(index, needing);
  assert.match(out, /offers: \[download.submit, queue\]\n    requires: \[programs, personal\]\n    contract: v1/);
  assert.equal(fill(out, needing), out);
  assert.doesNotMatch(fill(out, manifests), /requires/);
});

test("where a plugin's upstream usually runs comes from its manifest", () => {
  const local = { ...manifests, fetcher: { ...manifests.fetcher, upstream: "local" } };
  const out = fill(index, local);
  assert.match(out, /icon: icons\/download.svg\n    uses: \[downloader\]\n    offers: \[download.submit, queue\]\n    upstream: local\n    contract: v1/);
  assert.equal(fill(out, local), out);
  // Dropped from the manifest, it's dropped from the index.
  assert.doesNotMatch(fill(out, manifests), /upstream/);
});

test("filling it again changes nothing", () => {
  const once = fill(index, manifests);
  assert.equal(fill(once, manifests), once);
});

test("a plugin with no manifest is refused", () => {
  assert.throws(() => fill(index, { fetcher: manifests.fetcher }), /shelf/);
});

test("the maturity table in the project status is the index's statuses", () => {
  const status = "intro\n\n| Maturity | Plugins |\n|---|---|\n| In use | old |\n\nafter\n";
  const out = maturity(status, index.replace("status: tested-deployed", "status: prototype"));
  assert.equal(
    out,
    "intro\n\n| Maturity | Plugins |\n|---|---|\n| In use | none |\n| Tested against its upstream | none |\n" +
      "| Tested in the deployed stack | `shelf` |\n| Prototype | `fetcher` |\n\nafter\n",
  );
  assert.equal(maturity(out, index.replace("status: tested-deployed", "status: prototype")), out);
});

const published = `plugins:
  - id: fetcher
    versions:
      - version: 0.1.0
        image: ghcr.io/o/palantarr-plugin-fetcher-integration:main
        wasm: ghcr.io/o/palantarr-plugin-fetcher-integration-wasm:main
  - id: shelf
    versions:
      - version: 0.1.0
        image: ghcr.io/o/palantarr-plugin-shelf:main
        wasm: ghcr.io/o/palantarr-plugin-shelf-wasm:main
  - id: planned
    status: planned
`;
const dirs = { fetcher: "fetcher-integration", shelf: "palantarr-shelf" };
const built = {
  images: ["fetcher-integration", "palantarr-shelf"],
  wasm: ["fetcher-integration", "palantarr-shelf"],
  processes: [],
};

test("image and Wasm references name what CI publishes from the plugin's folder", () => {
  assert.deepEqual(artifacts(published, dirs, built), [
    "shelf: image ghcr.io/o/palantarr-plugin-shelf:main isn't palantarr-plugin-palantarr-shelf",
    "shelf: wasm ghcr.io/o/palantarr-plugin-shelf-wasm:main isn't palantarr-plugin-palantarr-shelf-wasm",
  ]);
  const fixed = published.replaceAll("plugin-shelf", "plugin-palantarr-shelf");
  assert.deepEqual(artifacts(fixed, dirs, built), []);
});

test("a reference CI doesn't build is refused", () => {
  assert.deepEqual(artifacts(published, dirs, { images: ["palantarr-shelf"], wasm: [], processes: [] }).slice(0, 2), [
    "fetcher: image ghcr.io/o/palantarr-plugin-fetcher-integration:main: fetcher-integration has no Dockerfile",
    "fetcher: wasm ghcr.io/o/palantarr-plugin-fetcher-integration-wasm:main: fetcher-integration isn't a cdylib",
  ]);
});

test("a process-bound plugin lists no Wasm component", () => {
  const spawning = { images: built.images, wasm: ["palantarr-shelf"], processes: ["fetcher-integration"] };
  assert.deepEqual(artifacts(published, dirs, spawning).slice(0, 1), [
    "fetcher: wasm ghcr.io/o/palantarr-plugin-fetcher-integration-wasm:main: fetcher-integration runs a process, so it can't run hosted",
  ]);
  const native = published.replace("        wasm: ghcr.io/o/palantarr-plugin-fetcher-integration-wasm:main\n", "");
  assert.deepEqual(artifacts(native.replaceAll("plugin-shelf", "plugin-palantarr-shelf"), dirs, spawning), []);
});

test("a plugin that runs a process isn't built as a Wasm component", () => {
  assert.deepEqual(hostable({ wasm: ["fetcher-integration", "palantarr-shelf"], processes: ["fetcher-integration"] }), [
    "fetcher-integration runs a process, so it can't run hosted: drop `cdylib` from its Cargo.toml",
  ]);
  assert.deepEqual(hostable({ wasm: ["palantarr-shelf"], processes: ["fetcher-integration"] }), []);
});

test("a versioned plugin with no folder is refused", () => {
  assert.deepEqual(artifacts(published, { shelf: "shelf" }, { images: ["shelf"], wasm: ["shelf"], processes: [] }), [
    "fetcher: no plugin folder",
  ]);
});

test("a plugin folder with no entry in the index is named", () => {
  assert.deepEqual(unlisted(index, ["fetcher", "newcomer"]), ["newcomer"]);
  assert.deepEqual(unlisted(index, ["fetcher"]), []);
});
