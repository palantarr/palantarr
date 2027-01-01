// What the request screens share: what there is to ask for, what may be
// asked for, and what the user asked for already.
import { test } from "node:test";
import assert from "node:assert/strict";
import { asked, forget, knownFor, MODES, modeWords, searchLine, tagFollowed, takes } from "../ui/asking.js";

test("the search line names the media types there are to ask for, as a sentence", () => {
  const types = (...names) => names.map((name, i) => ({ id: `t${i}`, name }));
  assert.equal(searchLine(types("Movies", "TV Shows", "Games", "Comics")), "Search movies, TV shows, games, and comics");
  assert.equal(searchLine(types("Books")), "Search books");
  assert.equal(searchLine([{ id: "thing" }]), "Search thing");
});

test("only what its plugin takes requests for, and isn't in the library, may be asked for", () => {
  const takers = { shelf: { name: "Shelf", media_types: ["thing"] } };
  assert.equal(takes(takers, { plugin: "shelf", media_type: "thing" }), true);
  assert.equal(takes(takers, { plugin: "shelf", media_type: "thing", in_library: true }), false);
  assert.equal(takes(takers, { plugin: "shelf", media_type: "other" }), false);
  assert.equal(takes(takers, { plugin: "rack", media_type: "thing" }), false);
});

test("a request stands unless it was declined or failed, per variant", () => {
  const mine = [
    { plugin: "shelf", item_id: "1", status: "declined" },
    { plugin: "shelf", item_id: "1", variant: "big", status: "waiting" },
  ];
  assert.equal(asked(mine, null), undefined);
  assert.equal(asked(mine, "big").status, "waiting");
  assert.equal(asked([...mine, { plugin: "shelf", item_id: "1", status: "failed" }], null), undefined);
});

test("a tag follow's modes, in the order offered, each in words", () => {
  assert.deepEqual(MODES, ["notify", "request", "show"]);
  assert.deepEqual(MODES.map(modeWords), ["Notify me", "Add to my requests", "Just show me"]);
  assert.equal(modeWords("later"), "later", "a mode this screen doesn't know reads as itself");
});

test("a tag is followed whatever the case of its prefix and value", () => {
  const tags = [{ key: "k1", prefix: "director", value: "Ada Vance", mode: "notify" }];
  assert.equal(tagFollowed(tags, { prefix: "Director", value: "ada vance" }).key, "k1");
  assert.equal(tagFollowed(tags, { prefix: "cast", value: "Ada Vance" }), undefined);
  assert.equal(tagFollowed(tags, { prefix: "director", value: "Ada" }), undefined);
});

test("the item follows and the tag follows are one read", async () => {
  forget();
  const asked = [];
  const host = {
    call: async (method, path) => {
      asked.push(`${method} ${path}`);
      return { follows: [{ key: "i1" }], tags: [{ key: "t1" }] };
    },
  };
  const k = knownFor(host);
  assert.deepEqual((await k.follows).map((f) => f.key), ["i1"]);
  assert.deepEqual((await k.tags).map((f) => f.key), ["t1"]);
  assert.deepEqual(asked, ["GET follows"]);
  forget();
});

test("an answer without tag follows has none", async () => {
  forget();
  const k = knownFor({ call: async () => ({ follows: [] }) });
  assert.deepEqual(await k.tags, []);
  forget();
});
