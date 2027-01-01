// Following a tag: the tag.action component (palantarr-follow-tag) and the
// Requests view's Following tab, on the fake host of screens.mjs.
// Run with `node --test plugins/palantarr-requests/tests/*.test.mjs`.
import { test } from "node:test";
import assert from "node:assert/strict";

import { errors, fakeHost, settled, shown } from "./screens.mjs";

const FOLLOWED = {
  key: "u|director|ada vance", prefix: "director", value: "Ada Vance", media_types: [], mode: "request",
  created_at: "2026-12-01T10:00:00Z", checked_at: "2026-12-14T09:00:00Z",
  titles: [
    { plugin: "films", media_type: "movie", id: "1", title: "Harbour Fog", release_date: "2027-03-01", requested: true },
    { plugin: "films", media_type: "movie", id: "2", title: "Still Water", requested: false },
    { plugin: "films", media_type: "movie", id: "3", title: "Night Tide", requested: false, refused: "not allowed for you, by the policies" },
  ],
};

// --- palantarr-follow-tag ---

test("an unfollowed tag offers Follow, then the three modes; one chosen follows it so", async () => {
  const { host, calls, toasts } = fakeHost({
    "GET follows": { follows: [], tags: [] },
    "POST tags/follow": (body) => ({ ...FOLLOWED, mode: body.mode, titles: [] }),
  }, { context: { prefix: "director", value: "Ada Vance" } });
  const chip = await shown("palantarr-follow-tag", host);
  assert.ok(chip.button("Follow"));
  assert.equal(chip.textContent, "Follow", "nothing else, not even a null");
  await chip.click("Follow");
  assert.doesNotMatch(chip.textContent, /null|undefined/);
  for (const words of ["Notify me", "Add to my requests", "Just show me"]) assert.ok(chip.button(words), words);
  await chip.click("Notify me");
  assert.deepEqual(calls.at(-1), ["POST", "tags/follow", { prefix: "director", value: "Ada Vance", mode: "notify" }]);
  assert.ok(chip.button("Following: Notify me"));
  assert.deepEqual(toasts, [["Following director: Ada Vance: Notify me", false]]);
});

test("a followed tag reads as its mode, whatever the case it's shown in; its mode changes, and it's unfollowed", async () => {
  const { host, calls } = fakeHost({
    "GET follows": { follows: [], tags: [FOLLOWED] },
    "POST tags/follow": (body) => ({ ...FOLLOWED, mode: body.mode }),
    "POST tags/unfollow": (body) => ({ unfollowed: body.key }),
  }, { context: { prefix: "Director", value: "ada vance" } });
  const chip = await shown("palantarr-follow-tag", host);
  assert.equal(chip.textContent, "Following: Add to my requests");
  await chip.click("Following: Add to my requests");
  assert.doesNotMatch(chip.textContent, /null|undefined/);
  assert.equal(chip.button("Add to my requests").attrs["aria-pressed"], "true");
  await chip.click("Just show me");
  assert.equal(calls.at(-1)[2].mode, "show");
  assert.ok(chip.button("Following: Just show me"));
  await chip.click(/^Following/);
  await chip.click("Unfollow");
  assert.deepEqual(calls.at(-1), ["POST", "tags/unfollow", { key: FOLLOWED.key }]);
  assert.ok(chip.button("Follow"));
});

test("following waits, its step shown; a failure is logged and said, with a Retry that follows", async (t) => {
  const told = errors(t);
  let answer;
  let failing = true;
  const { host, toasts } = fakeHost({
    "GET follows": { follows: [], tags: [] },
    "POST tags/follow": (body) => new Promise((resolve, reject) => {
      answer = () => (failing ? reject(new Error("down")) : resolve({ ...FOLLOWED, mode: body.mode }));
    }),
  }, { context: { prefix: "genre", value: "Horror" } });
  const chip = await shown("palantarr-follow-tag", host);
  await chip.click("Follow");
  const clicked = chip.button("Just show me").attrs.onclick({});
  await settled();
  const busy = chip.button("Following…");
  assert.ok(busy, "the step is shown");
  assert.equal(busy.disabled, true, "and the button waits");
  answer();
  await clicked;
  await settled();
  assert.match(chip.textContent, /Couldn't follow genre: Horror: down/);
  assert.equal(told.length, 1);
  assert.deepEqual(toasts.at(-1), ["Couldn't follow genre: Horror: down", true]);
  failing = false;
  const retried = chip.button("Retry").attrs.onclick({});
  await settled();
  answer();
  await retried;
  await settled();
  assert.ok(chip.button("Following: Just show me"));
  assert.doesNotMatch(chip.textContent, /Couldn't/);
});

test("follows that can't be read are said, with a Retry, and no Follow is offered meanwhile", async (t) => {
  errors(t);
  let failing = true;
  const { host } = fakeHost({
    "GET follows": () => { if (failing) throw new Error("offline"); return { follows: [], tags: [] }; },
  }, { context: { prefix: "genre", value: "Horror" } });
  const chip = await shown("palantarr-follow-tag", host);
  assert.match(chip.textContent, /Couldn't load your follows/);
  assert.equal(chip.button("Follow"), undefined);
  failing = false;
  await chip.click("Retry");
  assert.ok(chip.button("Follow"));
});

// --- The Following tab ---

/** The Requests view's Following tab over `tags`. */
function followingTab(tags, routes = {}) {
  const fake = fakeHost({
    "GET mine": { requests: [], can_approve: false },
    "GET takers": {},
    "GET follows": { follows: [{ key: "i1", plugin: "films", media_type: "movie", title: "Paper Boats", created_at: "2026-12-01T00:00:00Z" }], tags },
    "GET problems": { problems: [] },
    "GET removals": { removals: [] },
    ...routes,
  });
  return { ...fake, open: () => shown("palantarr-requests", fake.host, (s) => { s.tab = "follows"; }) };
}

test("the Following tab lists item follows, then each tag followed: its mode, when checked, what it found", async () => {
  const { open } = followingTab([FOLLOWED]);
  const view = await open();
  const text = view.textContent;
  assert.match(text, /Following \(2\)/);
  assert.match(text, /Paper Boats/);
  assert.match(text, /director: Ada Vance/);
  assert.match(text, /Checked/);
  assert.match(text, /Harbour Fog/);
  assert.match(text, /Still Water/);
  assert.match(text, /Requested/);
  const refused = view.all().find((e) => e.attrs.text === "Refused");
  assert.ok(refused, `a title refused is marked so: ${text}`);
  assert.equal(refused.attrs.title, "not allowed for you, by the policies", "saying why");
  assert.doesNotMatch(text, /null|undefined/);
  const select = view.all().find((e) => e.tag === "select");
  assert.equal(select.value, "request");
  assert.deepEqual(select.children.map((o) => o.textContent), ["Notify me", "Add to my requests", "Just show me"]);
});

test("a tag's mode changed there is sent; Unfollow takes it off the list", async () => {
  const { open, calls, toasts } = followingTab([FOLLOWED], {
    "POST tags/follow": (body) => ({ ...FOLLOWED, mode: body.mode }),
    "POST tags/unfollow": (body) => ({ unfollowed: body.key }),
  });
  const view = await open();
  const select = view.all().find((e) => e.tag === "select");
  select.value = "notify";
  await select.attrs.onchange({ target: select, currentTarget: select });
  await settled();
  assert.deepEqual(calls.at(-1), ["POST", "tags/follow", { prefix: "director", value: "Ada Vance", mode: "notify" }]);
  assert.deepEqual(toasts.at(-1), ["director: Ada Vance: Notify me", false]);
  const unfollow = view.all().find((e) => e.tag === "button" && e.attrs["aria-label"] === "Unfollow director: Ada Vance");
  await unfollow.attrs.onclick({ currentTarget: unfollow });
  await settled();
  assert.deepEqual(calls.at(-1), ["POST", "tags/unfollow", { key: FOLLOWED.key }]);
  assert.doesNotMatch(view.textContent, /director: Ada Vance/);
  assert.match(view.textContent, /Following \(1\)/);
});

test("a mode that can't be changed goes back, said with a Retry", async (t) => {
  const told = errors(t);
  const { open } = followingTab([FOLLOWED], { "POST tags/follow": () => { throw new Error("refused"); } });
  const view = await open();
  const select = view.all().find((e) => e.tag === "select");
  select.value = "show";
  await select.attrs.onchange({ target: select, currentTarget: select });
  await settled();
  assert.equal(select.value, "request");
  assert.match(view.textContent, /Couldn't change how you follow director: Ada Vance: refused/);
  assert.ok(view.button("Retry"));
  assert.equal(told.length, 1);
});

test("a tag whose last check failed says why, with a Retry", async (t) => {
  errors(t);
  const { open } = followingTab([{ ...FOLLOWED, error: "the catalogue didn't answer", titles: [] }]);
  const view = await open();
  assert.match(view.textContent, /the catalogue didn't answer/);
  assert.ok(view.button("Retry"));
});

test("following nothing says how: an item's Follow, or a tag from the library", async () => {
  const { open } = followingTab([], { "GET follows": { follows: [], tags: [] } });
  const view = await open();
  assert.match(view.textContent, /Not following anything/);
  assert.match(view.textContent, /library/);
});
