// Every plugin ships a user guide and an admin guide, and serves both.
import { test } from "node:test";
import assert from "node:assert/strict";
import { problems } from "../plugin-docs.mjs";

const guide = (section, path) => ({ section, path, label: "x" });
const all = () => true;

test("a plugin with both guides, served, has no problems", () => {
  const m = { id: "p", docs: [guide("operating", "operating.md"), guide("administering", "README.md")] };
  assert.deepEqual(problems(m, all), []);
});

test("a missing guide is named by its section", () => {
  assert.deepEqual(problems({ id: "p", docs: [guide("administering", "README.md")] }, all), ["p: no operating guide"]);
  assert.deepEqual(problems({ id: "p" }, all), ["p: no operating guide", "p: no administering guide"]);
});

test("a guide declared but not served is a problem", () => {
  const m = { id: "p", docs: [guide("operating", "operating.md"), guide("administering", "README.md")] };
  assert.deepEqual(problems(m, (path) => path !== "operating.md"), ["p: declares operating.md but doesn't serve it"]);
});
