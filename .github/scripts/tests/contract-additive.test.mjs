// The contract only gains things: each case is a schema before and after,
// and what the second lost.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { breaks, refused } from "../check-contract-additive.mjs";

const text = { type: "string" };
const ref = (name) => ({ $ref: `#/$defs/${name}` });
const object = (properties, required = []) => ({ type: "object", properties, required });
const orNull = (schema) => ({ anyOf: [schema, { type: "null" }] });
const tagged = (kind, more = {}) => object({ kind: { const: kind, type: "string" }, ...more }, ["kind", ...Object.keys(more)]);

const CASES = [
  ["nothing changed", { A: object({ x: text }) }, { A: object({ x: text }) }, []],
  ["an optional field and a type added", { A: object({ x: text }) }, { A: object({ x: text, y: ref("B") }), B: object({}) }, []],
  ["words changed", { A: { ...object({ x: text }), description: "one" } }, { A: { ...object({ x: text }), description: "two" } }, []],
  ["a field gone", { A: object({ x: text, y: text }) }, { A: object({ x: text }) }, ["A.y: gone"]],
  ["a type gone", { A: object({ x: text }), B: object({ y: text }) }, { B: object({ y: text }) }, ["A: gone"]],
  ["a type of the same shape by another name", { A: object({ x: ref("B") }), B: object({ y: text }) }, { A: object({ x: ref("C") }), C: object({ y: text, z: text }) }, []],
  ["a field's type changed", { A: object({ x: text }) }, { A: object({ x: { type: "boolean" } }) }, ["A.x: was string, is boolean"]],
  ["a number's kind changed", { A: object({ x: { type: "integer", format: "uint32" } }) }, { A: object({ x: { type: "integer", format: "int64" } }) }, ["A.x: was integer uint32, is integer int64"]],
  ["a field that may now be null", { A: object({ x: text }) }, { A: object({ x: { type: ["string", "null"] } }) }, ["A.x: was string, is null or string"]],
  ["null written another way", { A: object({ x: { type: ["string", "null"] } }) }, { A: object({ x: orNull(text) }) }, []],
  ["a field newly required", { A: object({ x: text }) }, { A: object({ x: text }, ["x"]) }, ["A.x: now required"]],
  ["a required field added", { A: object({ x: text }) }, { A: object({ x: text, y: text }, ["y"]) }, ["A.y: now required"]],
  ["a list's entries changed", { A: object({ x: { type: "array", items: text } }) }, { A: object({ x: { type: "array", items: { type: "boolean" } } }) }, ["A.x[]: was string, is boolean"]],
  ["a map's values changed", { A: { type: "object", additionalProperties: text } }, { A: { type: "object", additionalProperties: { type: "boolean" } } }, ["A{}: was string, is boolean"]],
  ["a type put in place of its fields", { A: object({ x: object({ y: text }) }) }, { A: object({ x: ref("B") }), B: object({ y: text }) }, []],
  ["and one that lost a field", { A: object({ x: object({ y: text }) }) }, { A: object({ x: ref("B") }), B: object({ z: text }) }, ["A.x.y: gone"]],
  ["a value added, its words now its own", { A: { type: "string", enum: ["a", "b"] } }, { A: { oneOf: [{ const: "c", type: "string" }, { type: "string", enum: ["b", "a"] }] } }, []],
  ["a value gone", { A: { type: "string", enum: ["a", "b"] } }, { A: { type: "string", enum: ["a"] } }, ['A: value "b" is gone']],
  ["a variant added before the others", { A: { oneOf: [tagged("a", { x: text }), tagged("b")] } }, { A: { oneOf: [tagged("new"), tagged("a", { x: text }), tagged("b")] } }, []],
  ["a variant gone", { A: { oneOf: [tagged("a"), tagged("b")] } }, { A: { oneOf: [tagged("b")] } }, ['A: kind "a" is gone']],
  ["a variant's field gone", { A: { oneOf: [tagged("a", { x: text }), tagged("b")] } }, { A: { oneOf: [tagged("b"), tagged("a")] } }, ['A (kind "a").x: gone']],
  ["a variant named by its one field", { A: { oneOf: [object({ a: text }, ["a"]), object({ b: text }, ["b"])] } }, { A: { oneOf: [object({ c: text }, ["c"]), object({ b: text }, ["b"])] } }, ['A: variant "a" is gone']],
  ["a field beside a type's variants gone", { A: { ...object({ id: text }), oneOf: [tagged("a")] } }, { A: { ...object({}), oneOf: [tagged("a")] } }, ['A (kind "a").id: gone']],
  ["a type of itself", { A: object({ x: ref("A") }) }, { A: object({ x: ref("A"), y: text }) }, []],
  ["one of itself, renamed", { A: object({ x: ref("A") }) }, { B: object({ x: ref("B"), y: text }) }, []],
];

for (const [name, last, now, want] of CASES) {
  test(name, () => assert.deepEqual(breaks({ $defs: last }, { $defs: now }), want));
}

const had = { $defs: { A: object({ x: text, y: text }) } };
const lost = { $defs: { A: object({ x: text }) } };

test("a deliberate change is accepted by its line, with why", () => {
  const of = (accepted) => refused({ released: null, merged: had, now: lost, accepted });
  assert.deepEqual(of({}).merged, ["A.y: gone"]);
  assert.deepEqual(of({ "A.y: gone": " " }).merged, ["A.y: gone"], "no reason given");
  assert.deepEqual(of({ "A.y: gone": "one field for two" }), { released: [], merged: [] });
});

test("what a release has isn't accepted away", () => {
  const found = refused({ released: had, merged: lost, now: lost, accepted: { "A.y: gone": "a reason" } });
  assert.deepEqual(found, { released: ["A.y: gone"], merged: [] });
});

test("the contract as it is compares with itself, every type read", () => {
  const now = JSON.parse(readFileSync("docs/developing/plugins/contract.schema.json", "utf8"));
  assert.deepEqual(breaks(now, now), []);
  const without = structuredClone(now);
  delete without.$defs.Manifest.properties.viewers;
  assert.deepEqual(breaks(now, without).filter((b) => b.startsWith("Manifest.")), ["Manifest.viewers: gone"]);
});
