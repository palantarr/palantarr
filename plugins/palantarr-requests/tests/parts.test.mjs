// Asking for part of a title, and statuses that follow while a screen is
// open.
import { test } from "node:test";
import assert from "node:assert/strict";

import { errors, fakeHost, settled, shown } from "./screens.mjs";

const PARTS = { parts: [
  { id: "s1", label: "Season 1", available: true, parts: [{ id: "s1e1", label: "One", available: true }] },
  { id: "s2", label: "Season 2", parts: [{ id: "s2e1", label: "Two", available: true }, { id: "s2e2", label: "Three" }] },
  { id: "s3", label: "Season 3", parts: [{ id: "s3e1", label: "Four" }] },
] };
const SHOW = { plugin: "tv", media_type: "series", item_id: "7", title: "Night Shift" };
const TAKERS = { tv: { name: "TV", media_types: ["series"], parts: ["series"] } };
const asked = (over) => ({ key: "k", plugin: "tv", item_id: "7", title: "Night Shift", media_type: "series", status: "downloading", progress: 10, created_at: "2026-12-01T00:00:00Z", ...over });

/** An item's Request over `mine`, `PARTS` its parts. */
function button(mine, { context = SHOW, routes = {} } = {}) {
  const fake = fakeHost({
    "GET takers": TAKERS,
    "GET mine": () => ({ requests: mine, can_approve: false }),
    "GET follows": { follows: [], tags: [] },
    "GET parts": PARTS,
    "POST requests": (body) => asked({ status: "approved", parts: body.parts, part_names: ["Season 2"] }),
    ...routes,
  }, { context });
  return { ...fake, open: () => shown("palantarr-request-button", fake.host) };
}

const rowOf = (view, name) => view.all().find((e) => e.tag === "label" && e.textContent.startsWith(name));
const box = (view, name) => rowOf(view, name).all().find((e) => e.tag === "input");
async function tick(view, name, on = true) {
  const input = box(view, name);
  input.checked = on;
  await input.attrs.onchange({ target: input });
}

const news = async (t, kind) => {
  window.dispatchEvent(new CustomEvent("palantarr:event", { detail: { kind } }));
  t.mock.timers.tick(600);
  t.mock.timers.reset();
  await settled();
  await settled();
};

test("parts are chosen from those there are; one held or asked for already isn't offered", async () => {
  const { open, calls } = button([asked({ parts: ["s3"], part_names: ["Season 3"] })]);
  const view = await open();
  assert.match(view.textContent, /Season 3: Downloading 10%/);
  await view.click("Choose parts");
  assert.ok(box(view, "Season 1").disabled && box(view, "Season 3").disabled && box(view, "Four").disabled);
  assert.match(rowOf(view, "Season 1").textContent, /In library/);
  assert.equal(view.button(/^Request parts$/).disabled, true, "nothing chosen yet");

  await tick(view, "Three");
  assert.ok(view.button("Request 1 part"));
  await tick(view, "Season 2");
  assert.ok(box(view, "Three").checked && box(view, "Three").disabled, "in the season chosen");
  await view.click("Request 1 part");
  assert.deepEqual(calls.at(-1)[2].parts, ["s2"]);
  assert.match(view.textContent, /Season 2: On its way/);
  assert.equal(view.button("Cancel"), undefined, "put away once asked");
});

test("a title in the library still offers its parts, and not the whole of it", async () => {
  const view = await button([], { context: { ...SHOW, in_library: true } }).open();
  assert.ok(view.button("Choose parts"));
  assert.equal(view.button("Request"), undefined);
});

test("parts that don't load are said, with a Retry; a refusal keeps what was chosen", async (t) => {
  const told = errors(t);
  let down = true;
  const { open, toasts } = button([], { routes: {
    "GET parts": () => { if (down) throw new Error("no catalogue"); return PARTS; },
    "POST requests": () => { throw new Error("past your quota"); },
  } });
  const view = await open();
  await view.click("Choose parts");
  assert.match(view.textContent, /Couldn't load the parts of Night Shift: no catalogue/);
  down = false;
  await view.click("Retry");
  await tick(view, "Season 2");
  await view.click("Request 1 part");
  assert.ok(view.button("Request 1 part"));
  assert.deepEqual(toasts.at(-1), ["Not requested: past your quota", true]);
  assert.equal(told.length, 2);
});

test("an item's status follows news of it, but not over parts being chosen", async (t) => {
  let mine = [asked({ parts: ["s3"], part_names: ["Season 3"] })];
  const { open } = button([], { routes: { "GET mine": () => ({ requests: mine }) } });
  const view = await open();
  mine = [{ ...mine[0], status: "available" }];
  t.mock.timers.enable({ apis: ["setTimeout", "Date"], now: Date.now() + 5000 });
  await news(t, "download.completed");
  assert.match(view.textContent, /Season 3: Available/);
  await view.click("Choose parts");
  mine = [];
  t.mock.timers.enable({ apis: ["setTimeout", "Date"], now: Date.now() + 9000 });
  await news(t, "request.available");
  assert.ok(view.button("Cancel"), "still choosing");
});

test("the Requests view follows in place; a refresh that fails keeps what it showed", async (t) => {
  errors(t);
  let mine = () => ({ requests: [asked({ parts: ["a", "b", "c", "d"] })], can_approve: false });
  const { host, calls } = fakeHost({
    "GET mine": () => mine(), "GET takers": TAKERS, "GET follows": { follows: [], tags: [] },
    "GET problems": { problems: [] }, "GET removals": { removals: [] },
  });
  const view = await shown("palantarr-requests", host);
  assert.match(view.textContent, /a; b; c and 1 more/);
  const listen = () => t.mock.timers.enable({ apis: ["setTimeout"] });
  mine = () => ({ requests: [asked({ status: "available" })], can_approve: false });
  listen();
  await news(t, "media.imported");
  assert.match(view.textContent, /Available/);
  mine = () => { throw new Error("offline"); };
  listen();
  await news(t, "request.updated");
  assert.match(view.textContent, /Couldn't refresh requests: offline.*Available/);
  const read = calls.length;
  listen();
  await news(t, "job.finished");
  assert.equal(calls.length, read, "news of something else");
  view.tab = "follows";
  listen();
  await news(t, "request.updated");
  assert.equal(calls.length, read, "not on another tab");
});
