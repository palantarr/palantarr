// A report's values as people read them: a size by its field's kind.
import { test } from "node:test";
import assert from "node:assert/strict";
import { shown } from "../ui/draw.js";
import { bytes } from "../../../web/lib/el.js";

const show = shown(bytes);

test("a size is shown in its largest unit", () => {
  assert.equal(show(10_737_418_240, "bytes"), "10.0 GiB");
  assert.equal(show(4_194_304, "bytes"), "4.0 MiB");
  assert.equal(show(2048, "bytes"), "2 KiB");
});

test("any other value is shown as it is", () => {
  assert.equal(show(10_737_418_240, "number"), "10737418240");
  assert.equal(show(2.5, undefined), "2.50");
  assert.equal(show("ended", "bytes"), "ended");
});
