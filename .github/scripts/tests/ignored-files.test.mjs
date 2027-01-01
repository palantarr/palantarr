// A file git keeps and .gitignore names is left out wherever the files are
// added or listed afresh: a copy of the checkout, a lifted plugin.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import test from "node:test";

test("no file git keeps is one .gitignore names", () => {
  const ignored = execFileSync("git", ["ls-files", "-ci", "--exclude-per-directory=.gitignore"], { encoding: "utf8" });
  assert.deepEqual(ignored.split("\n").filter(Boolean), []);
});
