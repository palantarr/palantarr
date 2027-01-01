// The plans cite only open work, and an Order entry citing an item's
// findings (`N's CODE`) names findings that item has.
import { test } from "node:test";
import assert from "node:assert/strict";
import { problems } from "../check-planning.mjs";

const backlog = `# Backlog

## Order

ORDER

## Items

7. **Done item** **Done** (abc).
8. **Open item.**
     - **XA1** One. **Done** (abc), the XA1 bullet.
     - **XA2** Two.
       - **YB3** Nested.
9. **Partly done.** **Done** in part (abc).
10. **Settled bullet by bullet.**
     - One. **Done** (abc).
     - Two. **Done** in part (abc).
       **Done** (def): the rest.
     - Three. **Deferred** (assumed): later.
11. **One bullet left.**
     - One. **Done** (abc).
     - Two. **Done** in part (abc).
12. **One bullet done of three.**
     - One.
     - Two.
     - Three. **Done** (abc).
13. **Settled by the notes after them.**
     - One.
     - **Done** (abc), the One bullet.
     - Two.
     - **Done** in part (abc), the Two bullet.
     - **Done** (def): the rest of Two.
14. **One note after, one bullet open.**
     - One.
     - **Done** (abc), the One bullet.
     - Two.
`;
const roadmap = "# Roadmap\n\n## Now\n\n## Later\n";
const order = (entry) => problems(backlog.replace("ORDER", entry), roadmap);

test("an open item cited by number passes; a done one is named", () => {
  assert.deepEqual(order("1. 8 and 9, open"), []);
  assert.deepEqual(order("1. 7, done"), ["Backlog Order lists 7, which is done: 1. 7, done"]);
});

test("an item's findings, single, listed, ranged or as a group, pass", () => {
  assert.deepEqual(order("1. 8's XA1, XA2 and YB3, a range 8's XA1-XA2, a group 8's YB"), []);
  assert.deepEqual(order("1. 8's rest, 9's lows; 8's and 9's"), []);
});

test("an item that doesn't exist is named", () => {
  assert.deepEqual(order("1. 6's XA1"), ["Backlog Order cites 6's, which isn't an item: 1. 6's XA1"]);
});

test("a code naming no finding in its item is named, however it's cited", () => {
  assert.deepEqual(order("1. 8's XA1, XA9 and ZZ"), [
    "Backlog Order cites 8's XA9, not a finding of 8: 1. 8's XA1, XA9 and ZZ",
    "Backlog Order cites 8's ZZ, not a finding of 8: 1. 8's XA1, XA9 and ZZ",
  ]);
  assert.deepEqual(order("1. 8's XA1-XA3"), ["Backlog Order cites 8's XA3, not a finding of 8: 1. 8's XA1-XA3"]);
  assert.deepEqual(order("1. 9's XA1"), ["Backlog Order cites 9's XA1, not a finding of 9: 1. 9's XA1"]);
});

test("an item whose every bullet is Done or Deferred is done", () => {
  assert.deepEqual(order("1. 10, settled"), ["Backlog Order lists 10, which is done: 1. 10, settled"]);
  assert.deepEqual(order("1. 11, one bullet left"), []);
  assert.deepEqual(order("1. 12, its one Done on a bullet"), [], "a bullet's Done isn't the item's");
  assert.deepEqual(order("1. 13, noted after"), ["Backlog Order lists 13, which is done: 1. 13, noted after"]);
  assert.deepEqual(order("1. 14, one open"), []);
});

test("an ordered item says which code of ours it builds on, by a path that's there", () => {
  const plan = (item) => `# Backlog\n\n## Order\n\n1. 240: next\n\n## Items\n\n240. **New.** ${item}\n`;
  const there = (path) => path === "crates/sync";
  const found = (item) => problems(plan(item), "", there);
  assert.deepEqual(found("Builds on: `crates/sync`, its queue."), []);
  assert.deepEqual(found("Builds on:\n     `crates/sync`, its queue."), []);
  assert.match(found("A queue.")[0], /240 doesn't say what it builds on/);
  assert.match(found("Builds on: the usual.")[0], /240 doesn't say what it builds on/);
  assert.match(found("Builds on: `crates/gone`.")[0], /240 builds on crates\/gone, which isn't there/);
});
