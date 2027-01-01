// A title several plugins have: what its user asked for and follows is there
// whichever plugin's copy the panel is shown for, and what they do is done to
// the copy whose plugin takes requests.
// Run with `node --test plugins/palantarr-requests/tests/*.test.mjs`.
import { test } from "node:test";
import assert from "node:assert/strict";

import { fakeHost, shown } from "./screens.mjs";

const MANAGED = { plugin: "films", item_id: "1" };
const SERVED = { plugin: "player", item_id: "a9" };
const context = (copy, more = {}) => ({
  ...copy, media_type: "film", title: "Alpha", in_library: true, external_ids: { ref: "alpha" },
  sources: [MANAGED, SERVED].filter((c) => c !== copy), ...more,
});
const request = (over = {}) => ({ ...MANAGED, media_type: "film", title: "Alpha", status: "available", key: "k", ...over });

/** The title's panel for `ctx`, the user's requests and follows as given. */
const panel = async (ctx, { requests = [], follows = [], approves = false, takers = { films: { media_types: ["film"], parts: ["film"] } } } = {}) => {
  const { host, calls } = fakeHost({
    "GET takers": takers,
    "GET mine": { requests, can_approve: approves },
    "GET follows": { follows, tags: [] },
    "GET parts": { parts: [] },
    "POST follow": (b) => b,
    "POST unfollow": (b) => b,
    "POST requests": (b) => ({ ...b, status: "requested" }),
    "POST removals": (b) => b,
    "POST problems": (b) => b,
  }, { context: ctx, prompt: async () => "Seen it" });
  return { screen: await shown("palantarr-request-button", host), calls };
};

for (const copy of [MANAGED, SERVED]) {
  const by = `${copy.plugin}'s copy shown`;

  test(`a request made for the title shows, ${by}`, async () => {
    const { screen } = await panel(context(copy), { requests: [request()] });
    assert.match(screen.textContent, /Available/);
    assert.ok(screen.button("Request removal"), "what they asked for, they may ask to have removed");
  });

  test(`what's done to the title is done to the copy that takes requests, or was asked for, ${by}`, async () => {
    const { screen, calls } = await panel(context(copy, { in_library: false }));
    await screen.click("Request");
    const { plugin, item_id, external_ids } = calls.at(-1)[2];
    assert.deepEqual({ plugin, item_id, external_ids }, { ...MANAGED, external_ids: { ref: "alpha" } });
    const { screen: asked, calls: removed } = await panel(context(copy), { requests: [request()] });
    await asked.click("Request removal");
    assert.deepEqual([removed.at(-1)[2].plugin, removed.at(-1)[2].item_id], ["films", "1"]);
  });

  test(`a follow of either copy shows, and is the one unfollowed, ${by}`, async () => {
    for (const on of [MANAGED, SERVED]) {
      const { screen, calls } = await panel(context(copy), { follows: [{ ...on, media_type: "film", key: `${on.plugin}|${on.item_id}` }] });
      await screen.click("Following");
      assert.deepEqual(calls.at(-1), ["POST", "unfollow", { key: `${on.plugin}|${on.item_id}` }]);
    }
  });
}

test("what was asked for before it was held, by an id no copy here has, is known by an id they share", async () => {
  const before = { plugin: "catalogue", item_id: "77", external_ids: { REF: "alpha" } };
  const { screen } = await panel(context(SERVED), { requests: [request(before)], follows: [{ ...before, media_type: "film", key: "c|77" }] });
  assert.match(screen.textContent, /Available/);
  assert.ok(screen.button("Following"));
});

test("another title of the same id at another plugin has none of it", async () => {
  const beta = { plugin: "player", item_id: "1", media_type: "film", title: "Beta", in_library: true, external_ids: { ref: "beta" } };
  const { screen } = await panel(beta, { requests: [request()], follows: [{ ...MANAGED, media_type: "film", key: "k" }] });
  assert.doesNotMatch(screen.textContent, /Available/);
  assert.ok(screen.button("Follow"));
});
