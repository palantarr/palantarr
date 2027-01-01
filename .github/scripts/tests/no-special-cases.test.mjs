import assert from "node:assert/strict";
import { test } from "node:test";
import { covered, mediaTypes, problems } from "../no-special-cases.mjs";

const plugins = [
  { path: "plugins/a/src/lib.rs", text: 'const MEDIA_TYPE: &str = "saga";\npub const ZINE: &str = "zine";\nconst OTHER: &str = "other";\nMediaType::new(types::ZINE, "Zines")\nMediaType::new(\n  "reel", "Reels")\nMediaType::new("file", "Files")\n#[cfg(test)]\nmod tests { MediaType::new("made-up", "") }' },
];

test("the media types are those the plugins declare, less any program's own words and their tests'", () => {
  assert.deepEqual(mediaTypes(plugins), ["reel", "saga", "zine"]);
});

test("a line of the core's that names one is found; a comment's, a test's and part of a word aren't", () => {
  const files = [
    { path: "web/lib/nav.js", text: "// the 'saga' view\nif (type === 'saga') split();\nconst sagas = 'sagas';" },
    { path: "crates/server/src/x.rs", text: 'let t = "reel";\n#[cfg(all(test, feature = "plugin"))]\nmod tests { let t = "reel"; }' },
  ];
  assert.deepEqual(problems(files, ["reel", "saga"]), ["web/lib/nav.js:2: saga", "crates/server/src/x.rs:1: reel"]);
});

test("the core is its own code: no tests, no demo's data, no plugin", () => {
  const held = ["web/app.js", "crates/sdk/src/items.rs", "desktop/src/main.rs"];
  const not = ["web/tests/nav.test.mjs", "web/assets/demo/ui/x.js", "crates/server/tests/a.rs", "crates/sdk/src/testing/kept.rs", "plugins/library/src/lib.rs"];
  assert.deepEqual([...held, ...not].filter(covered), held);
});
