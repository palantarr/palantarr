// Every plugin that ships (plugins.sh images) is held to the contract by a
// test package's contract.rs: once, by the one its group takes with it
// (tools/lift-groups.json), or tests/stack where it stays.
import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { groupOf, read, repo } from "../../../tools/lift/groups.mjs";

test("each plugin that ships is held to the contract once, by its own group's tests", () => {
  const { groups } = JSON.parse(read("tools/lift-groups.json"));
  const held = readdirSync(join(repo, "tests"))
    .filter((t) => existsSync(join(repo, "tests", t, "tests", "contract.rs")))
    .flatMap((t) => [...read(`tests/${t}/tests/contract.rs`).matchAll(/^ {8}"([a-z0-9-]+)" => /gm)].map((m) => `${m[1]} by ${t}`));
  const ships = readdirSync(join(repo, "plugins")).filter((p) => existsSync(join(repo, "plugins", p, "Dockerfile")));
  assert.deepEqual(held.sort(), ships.map((p) => `${p} by ${groupOf(groups, p) ?? "stack"}`).sort());
});
