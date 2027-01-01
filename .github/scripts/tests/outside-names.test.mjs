// Only an integration plugin names an outside tool.
import { test } from "node:test";
import assert from "node:assert/strict";
import { ALLOWED, TERMS, covered, problems, schemes, tools, unused } from "../outside-names.mjs";

test("the tools are the integrations, less catalogues and common words, and their own terms", () => {
  assert.deepEqual(tools(["films-integration", "catalog-integration", "docker-integration"], ["catalog"]), ["films", ...TERMS]);
  assert.ok(TERMS.includes("moviehash"), "a file hash is named for how it's computed");
});

test("the core and the generic plugins are covered; integrations aren't", () => {
  assert.ok(covered("crates/server/src/media.rs"));
  assert.ok(covered("web/lib/api.js"));
  assert.ok(covered("plugins/activity/tests/integration.rs"));
  assert.ok(!covered("plugins/films-integration/src/lib.rs"));
  assert.ok(!covered("web/assets/demo/ui/library/library.js"), "copies of plugins' files");
  assert.ok(!covered("plugins/movies/tests/upstream/answers/a.json"), "recorded upstream answers");
  assert.ok(covered("crates/titles/src/lib.rs"), "every crate");
  assert.ok(covered("tools/pin-images.sh"));
  assert.ok(covered("plugins/activity/docs/README.md"), "a generic plugin's docs");
  assert.ok(!covered("crates/arr-client/src/lib.rs"), "the *arr client");
  assert.ok(!covered("crates/server/logo.png"));
  assert.ok(covered("palantarr.sh"), "the dev CLI");
  assert.ok(covered(".github/scripts/ci.sh"), "CI's scripts");
  assert.ok(covered(".github/workflows/ci.yml"), "CI's workflows");
  assert.ok(!covered(".github/clones.json"), "the copy-paste baseline, a list of paths");
  assert.ok(!covered(".github/scripts/outside-names.mjs"), "the check's own lists");
  assert.ok(covered("docs/developing/plugins/rust.md"), "the developer docs");
  assert.ok(covered("docs/administering/docker.md"), "an admin's docs");
  assert.ok(covered("docs/operating/using.md"), "a user's docs");
  assert.ok(covered("README.md"), "the front page");
  assert.ok(covered("deploy/helm/palantarr/templates/_helpers.tpl"), "chart templates");
  assert.ok(covered("deploy/docker/bake.hcl"), "an image build's");
  assert.ok(covered("crates/server/Dockerfile"), "a Dockerfile");
  assert.ok(covered("deploy/docker/plugin.Dockerfile"), "a shared base's Dockerfile");
  assert.ok(covered("deploy/dev/settings.template"), "a template");
  assert.ok(covered("deploy/dev/names.txt"), "a text file");
  assert.ok(covered("tools/record-upstream.sh"), "the recorder: what it records is each integration's own");
});

test("what must name a tool in CI says which, and why", () => {
  const files = [
    { path: ".github/scripts/tests/lift-plugin.test.mjs", text: "lift(\"films-integration\")" },
    { path: ".github/scripts/ci.sh", text: "films" },
  ];
  const allowed = [{ path: ".github/scripts/tests/lift-plugin.test.mjs", name: "films", why: "a plugin using a shared crate" }];
  assert.deepEqual(problems(files, ["films"], ["films"], allowed), [".github/scripts/ci.sh:1: films"]);
  for (const a of ALLOWED) assert.ok(a.why, `${a.path} says why it names ${a.name}`);
});

test("an allowance that matches nothing fails", () => {
  const files = [{ path: "plugins/demo-books/src/lib.rs", text: "credited to films" }];
  const allowed = [
    { path: "plugins/demo-books/", name: "films", why: "credited" },
    { path: "tools/gone/", name: "films", why: "a folder no longer there" },
    { path: "plugins/demo-books/", name: "catalog", why: "a name no longer said" },
  ];
  assert.deepEqual(problems(files, ["films", "catalog"], ["films", "catalog"], allowed), []);
  assert.deepEqual(unused(files, ["films", "catalog"], ["films", "catalog"], allowed), [allowed[1], allowed[2]]);
});

test("a line naming a tool is one, as a word", () => {
  const files = [
    { path: "crates/server/src/a.rs", text: "let p = \"films-integration\";\nlet q = \"filmset\";\nFilms here" },
    { path: "plugins/demo-books/src/lib.rs", text: "gutenberg" },
  ];
  assert.deepEqual(problems(files, ["films", "gutenberg"]), ["crates/server/src/a.rs:1: films", "crates/server/src/a.rs:3: films"]);
});

test("the shared schemes are read from their constants", () => {
  const source = ["//! Shared.", "", 'pub const CATALOG: &str = "catalog";', 'pub const SHELF: &str = "shelf";'];
  assert.deepEqual(schemes(source.join("\n")), ["catalog", "shelf"]);
});

test("the contract names no catalogue, shared or not", () => {
  const files = [
    { path: "crates/sdk/src/items.rs", text: "by catalog id" },
    { path: "crates/titles/src/scheme.rs", text: "pub const CATALOG: &str = \"catalog\";" },
  ];
  assert.deepEqual(problems(files, ["films"], ["films", "catalog"]), ["crates/sdk/src/items.rs:1: catalog"]);
});

test("the core names no catalogue either; the plugins and their libraries may", () => {
  const files = [
    { path: "crates/server/src/merge.rs", text: "catalog first" },
    { path: "web/lib/api.js", text: "catalog first" },
    { path: "deploy/dev/media.json", text: "catalog first" },
    { path: "docs/developing/plugins/rust.md", text: "catalog first" },
    { path: "crates/manager/src/lib.rs", text: "catalog first" },
    { path: "plugins/movies/src/lib.rs", text: "catalog first" },
  ];
  assert.deepEqual(problems(files, ["films"], ["films", "catalog"], []), [
    "crates/server/src/merge.rs:1: catalog",
    "web/lib/api.js:1: catalog",
    "deploy/dev/media.json:1: catalog",
    "docs/developing/plugins/rust.md:1: catalog",
  ]);
});
