// A plugin's grade is what the live suite runs: tested against its upstream
// when the suite runs it, and not otherwise.
import { test } from "node:test";
import assert from "node:assert/strict";
import { gradeProblems, liveSuitePlugins } from "../check-maturity.mjs";

const lib = `
impl TestStack {
    pub async fn start() -> Self {
        stack.mount("reports", json!({})).await;
    }
}`;
const tests = `
    let up = stack.mount("fetcher-integration", json!({ "url": "x" })).await;
    let shelf = stack
        .mount(
            "palantarr-shelf",
            json!({}),
        )
        .await;
    assert_eq!(item["plugin"], "palantarr-unmounted");
const PLUGINS: [&str; 2] = [
    "palantarr-listed",
    "listed-integration",
];
`;

test("the plugins the live suite mounts or lists, by folder", () => {
  assert.deepEqual(
    [...liveSuitePlugins([lib, tests])].sort(),
    ["fetcher-integration", "listed-integration", "palantarr-listed", "palantarr-shelf", "reports"],
  );
});

const index = (statuses) =>
  "plugins:\n" +
  Object.entries(statuses)
    .map(([id, status]) => `  - id: ${id}\n    name: X\n    status: ${status}\n    icon: x.svg\n`)
    .join("");

test("run by the live suite and graded upstream or in use, or neither: no problems", () => {
  const live = new Set(["fetcher-integration", "palantarr-shelf"]);
  const ok = index({ "fetcher-integration": "tested-upstream", "palantarr-shelf": "in-use", calendar: "tested-deployed", idle: "prototype" });
  assert.deepEqual(gradeProblems(ok, live), []);
});

test("a plugin the live suite runs graded lower is named", () => {
  const live = new Set(["fetcher-integration", "palantarr-shelf"]);
  assert.deepEqual(gradeProblems(index({ "fetcher-integration": "prototype", "palantarr-shelf": "tested-deployed" }), live), [
    "fetcher-integration: the live suite runs it, graded prototype, not tested-upstream",
    "palantarr-shelf: the live suite runs it, graded tested-deployed, not tested-upstream",
  ]);
});

test("a plugin graded upstream that the live suite doesn't run is named", () => {
  assert.deepEqual(gradeProblems(index({ "fetcher-integration": "tested-upstream" }), new Set()), [
    "fetcher-integration: graded tested-upstream, but the live suite doesn't run it",
  ]);
});

test("a plugin the live suite runs that the index doesn't list is named", () => {
  assert.deepEqual(gradeProblems(index({}), new Set(["ghost"])), ["ghost: the live suite runs it, not in registry/index.yaml"]);
});
