// No feature lands without the changelog: a `feat` commit since CHANGELOG.md
// last changed fails the check; history too shallow to tell passes, saying so.
import { test } from "node:test";
import assert from "node:assert/strict";
import { changelogVerdict } from "../check-changelog.mjs";

const commit = (sha, subject) => ({ sha, subject });

test("nothing since the changelog's commit passes", () => {
  const v = changelogVerdict({ lastChange: "aaa", since: [], shallow: new Set() });
  assert.equal(v.ok, true);
});

test("fixes, docs and the like since it pass", () => {
  const since = [commit("b", "fix(server): a thing"), commit("c", "docs: a page"), commit("d", "featherweight: not a type")];
  assert.equal(changelogVerdict({ lastChange: "aaa", since, shallow: new Set() }).ok, true);
});

test("a feat commit since it fails, naming it", () => {
  const since = [commit("b1", "fix(web): x"), commit("c2", "feat(web): a miniplayer"), commit("d3", "feat: bare"), commit("e4", "feat!: breaking")];
  const v = changelogVerdict({ lastChange: "aaa", since, shallow: new Set() });
  assert.equal(v.ok, false);
  assert.match(v.message, /c2 feat\(web\): a miniplayer/);
  assert.match(v.message, /d3 feat: bare/);
  assert.match(v.message, /e4 feat!: breaking/);
  assert.doesNotMatch(v.message, /b1/);
});

test("a feat commit that changes the changelog itself is its last change, so covered", () => {
  // The wrapper's range starts after the last change: the feat is not in `since`.
  assert.equal(changelogVerdict({ lastChange: "f00", since: [], shallow: new Set() }).ok, true);
});

test("a shallow clone cut at or before the changelog's commit passes with a note", () => {
  const since = [commit("c2", "feat(web): unseen")];
  const v = changelogVerdict({ lastChange: "edge", since, shallow: new Set(["edge"]) });
  assert.equal(v.ok, true);
  assert.match(v.message, /shallow/);
});

test("a shallow clone that still holds the changelog's commit is judged", () => {
  const since = [commit("c2", "feat(web): seen")];
  const v = changelogVerdict({ lastChange: "aaa", since, shallow: new Set(["older"]) });
  assert.equal(v.ok, false);
});

test("no commit of the changelog in the history passes with a note", () => {
  const v = changelogVerdict({ lastChange: null, since: [], shallow: new Set() });
  assert.equal(v.ok, true);
  assert.match(v.message, /no commit/);
});
