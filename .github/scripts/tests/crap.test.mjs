// The CRAP ratchet: no function's score rises, and a new one stays under 30.
import { test } from "node:test";
import assert from "node:assert/strict";
import { ratchet, regionsByFile } from "../crap.mjs";

const fn = (path, name, crap) => ({ path, name, line: 1, crap });

test("a score that holds passes, coverage's noise aside", () => {
  const base = [fn("crates/a/src/x.rs", "f", 40)];
  assert.deepEqual(ratchet(base, [fn("crates/a/src/x.rs", "f", 40)]), []);
  assert.deepEqual(ratchet(base, [fn("crates/a/src/x.rs", "f", 40.6)]), []);
});

test("a score that rises fails", () => {
  const base = [fn("crates/a/src/x.rs", "f", 40)];
  assert.equal(ratchet(base, [fn("crates/a/src/x.rs", "f", 45)]).length, 1);
});

test("a function moved within its crate keeps its score", () => {
  const base = [fn("crates/a/src/x.rs", "f", 40)];
  assert.deepEqual(ratchet(base, [fn("crates/a/src/x/scan.rs", "f", 40)]), []);
});

test("a new function passes under 30 and fails over it", () => {
  assert.deepEqual(ratchet([], [fn("plugins/b/src/lib.rs", "g", 29)]), []);
  assert.equal(ratchet([], [fn("plugins/b/src/lib.rs", "g", 31)]).length, 1);
});

test("functions of one name in a crate are held highest to highest", () => {
  const base = [fn("crates/a/src/x.rs", "new", 50), fn("crates/a/src/y.rs", "new", 35)];
  assert.deepEqual(ratchet(base, [fn("crates/a/src/y.rs", "new", 35), fn("crates/a/src/x.rs", "new", 50)]), []);
  assert.equal(ratchet(base, [fn("crates/a/src/x.rs", "new", 50), fn("crates/a/src/y.rs", "new", 40)]).length, 1);
  // A third of that name is new: under 30 it passes.
  assert.deepEqual(ratchet(base, [fn("crates/a/src/x.rs", "new", 50), fn("crates/a/src/y.rs", "new", 35), fn("crates/a/src/z.rs", "new", 5)]), []);
});

test("a score that fell, or a function gone, fails until the baseline is updated", () => {
  const base = [fn("crates/a/src/x.rs", "f", 40), fn("crates/a/src/x.rs", "g", 35)];
  const problems = ratchet(base, [fn("crates/a/src/x.rs", "f", 20)]);
  assert.equal(problems.length, 2);
  assert.ok(problems.every((p) => p.includes("--update")));
});

test("a line one share of the tests ran is covered, whatever another left", () => {
  const share = (hits) => ({ data: [{ functions: [{ filenames: ["/w/crates/a/src/x.rs"], regions: hits.map((n, i) => [i + 1, 1, i + 1, 9, n, 0, 0, 0]) }] }] });
  const regions = regionsByFile([share([1, 0, 0]), share([0, 2, 0])]).get("/w/crates/a/src/x.rs");
  assert.deepEqual(regions.map((r) => r.hit), [true, true, false]);
});
