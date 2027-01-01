// A report's CSV: every value as text a spreadsheet shows, never runs.
import { test } from "node:test";
import assert from "node:assert/strict";
import { csv } from "../ui/draw.js";

const rows = (...values) => ({ columns: ["title"], rows: values.map((title) => ({ title })) });

test("a cell a spreadsheet would take for a formula is written as text", () => {
  const out = csv(rows('=HYPERLINK("http://x")', "+1", "-1", "@SUM(1)", "\tx", "\rx", "Dune")).split("\n");
  assert.deepEqual(out.slice(1, -1), [
    `"'=HYPERLINK(""http://x"")"`,
    `"'+1"`,
    `"'-1"`,
    `"'@SUM(1)"`,
    `"'\tx"`,
    `"'\rx"`,
    `"Dune"`,
  ]);
});

test("a number is written as it is, a negative one included", () => {
  const out = csv({ series: [{ label: "Films", points: [{ label: "=x", value: -3 }, { label: "Drama", value: 2.5 }] }] }).split("\n");
  assert.deepEqual(out.slice(1, -1), [`"Films","'=x","-3"`, `"Films","Drama","2.50"`]);
});

test("quotes, commas, newlines and unicode come out intact", () => {
  const out = csv(rows('say "hi", then\nleave ✓'));
  assert.equal(out, `"title"\n"say ""hi"", then\nleave ✓"\n`);
});
