// The copy-paste ratchet: no new clone, and the baseline only shrinks.
import { test } from "node:test";
import assert from "node:assert/strict";
import { clones, compare } from "../clones.mjs";

const dup = (fragment, a = "a.rs", b = "b.rs") => ({
  fragment,
  firstFile: { name: a, start: 1, end: 9 },
  secondFile: { name: b, start: 20, end: 28 },
});

test("a clone is known by its text, whitespace aside, wherever it moves", () => {
  const [one] = clones({ duplicates: [dup("fn a() {\n    x\n}")] });
  const [moved] = clones({ duplicates: [dup("fn a() {  x }", "c.rs", "d.rs")] });
  assert.equal(one.id, moved.id);
  assert.deepEqual(one.files, ["a.rs:1-9", "b.rs:20-28"]);
});

test("the baseline's clones pass, a new one fails", () => {
  const base = clones({ duplicates: [dup("one")] });
  assert.deepEqual(compare(base, base), { added: [], gone: [] });
  const now = clones({ duplicates: [dup("one"), dup("two")] });
  assert.deepEqual(compare(base, now).added.map((c) => c.id), clones({ duplicates: [dup("two")] }).map((c) => c.id));
});

test("a clone fixed but still in the baseline fails, so the baseline shrinks", () => {
  const base = clones({ duplicates: [dup("one"), dup("two")] });
  const now = clones({ duplicates: [dup("one")] });
  assert.equal(compare(base, now).gone.length, 1);
});

test("the same text cloned twice more counts each time", () => {
  const base = clones({ duplicates: [dup("one")] });
  const now = clones({ duplicates: [dup("one"), dup("one", "e.rs", "f.rs")] });
  assert.equal(compare(base, now).added.length, 1);
});
