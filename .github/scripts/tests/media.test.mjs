// The dev stack's real media (deploy/dev/media.json): what's asked for, what's
// skipped and why, and when a title is held.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import {
  lacking,
  reachable,
  approvable,
  asked,
  asking,
  consumers,
  downloads,
  held,
  kept,
  listed,
  loop,
  pendingGrants,
  plan,
  standing,
  stuck,
  taken,
  unconfigured,
} from "../lib/media.mjs";

const repo = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..");
const film = { title: "A Film", media_type: "movie", plugin: "films", item_id: "7", needs: ["catalog"] };
const book = { title: "A Book", media_type: "book", plugin: "shelf", item_id: "9" };
const file = { title: "a-file.zip", media_type: "file", plugin: "folder" };

test("a title is asked for when its plugin and what it needs run, configured", () => {
  const seed = { titles: [film, book] };
  assert.deepEqual(plan(seed, { registered: ["films", "shelf", "catalog"], unconfigured: [] }), { asks: [film, book], skipped: [] });
  assert.deepEqual(plan(seed, { registered: ["films", "shelf", "catalog"], unconfigured: ["catalog"] }), {
    asks: [book],
    skipped: [{ title: film, why: "catalog has no settings given" }],
  });
  assert.deepEqual(plan(seed, { registered: ["films", "catalog"], unconfigured: [] }), {
    asks: [film],
    skipped: [{ title: book, why: "shelf isn't running" }],
  });
});

test("the loop runs its plugins, and each title's whose needs are given", () => {
  const seed = { plugins: ["asks", "fetches"], titles: [film, book] };
  assert.deepEqual(loop(seed, []), ["asks", "fetches", "shelf"], "the film needs the catalogue's settings");
  assert.deepEqual(loop(seed, ["catalog"]), ["asks", "fetches", "films", "catalog", "shelf"]);
});

test("the plugins without their settings, from the Doctor", () => {
  // Its lines: each check, then the summary.
  const doctor = [
    { id: "plugin-config:catalog", label: "Catalog: configured", ok: false },
    { id: "plugin-config:shelf", label: "Shelf: configured", ok: true },
    { id: "plugin-check:films:upstream", ok: false },
    { health: "amber", checked_at: "2026-12-08T00:00:00Z" },
  ];
  assert.deepEqual(unconfigured(doctor), ["catalog"]);
});

test("a title is held when its plugin lists it available", () => {
  const items = [
    { plugin: "films", title: "a film", available: false },
    { plugin: "other", title: "A Book", available: true },
  ];
  assert.equal(held(film, items), false, "listed, not yet available");
  assert.equal(held(film, [{ plugin: "films", title: "A Film", available: true }]), true);
  assert.equal(held(book, items), false, "another plugin's");
});

test("a title naming its file is held only with that file", () => {
  const game = { title: "A Game", media_type: "game", plugin: "games", item_id: "3", file: "^one/.*\\.rom$" };
  const as = (...names) => [{ plugin: "games", title: "A Game", available: true, files: names.map((name) => ({ name })) }];
  assert.equal(held(game, as("one/A Game/a.ROM")), true);
  assert.equal(held(game, as("two/A Game/a.rom")), false, "another folder's");
  assert.equal(held(game, as("one/A Game/a.bin")), false, "another kind of file");
  assert.equal(held(game, as()), false, "no file listed");
});

test("a title with no id is only listed: nothing asked, looked for as one asked", () => {
  assert.equal(listed(file), true);
  assert.equal(listed(book), false);
  assert.deepEqual(plan({ titles: [file] }, { registered: ["folder"], unconfigured: [] }), { asks: [file], skipped: [] });
  assert.equal(held(file, [{ plugin: "folder", title: "a-file.zip", available: true }]), true);
});

test("a title asked for already isn't asked again", () => {
  const mine = { requests: [{ plugin: "films", item_id: "7", status: "approved" }] };
  assert.equal(asked(mine, film), true);
  assert.equal(asked(mine, book), false);
  assert.equal(asked([{ plugin: "shelf", item_id: "9" }], book), true);
});

test("a request being asked for says where it stands: its status and message, or not kept yet", () => {
  const mine = { requests: [{ plugin: "films", item_id: "7", status: "requested", message: "Searching" }, { plugin: "shelf", item_id: "9", status: "waiting" }] };
  assert.equal(standing(mine, film), "requested: Searching");
  assert.equal(standing(mine, book), "waiting");
  assert.equal(standing({ requests: [] }, film), "not kept yet");
});

test("a title's request carries its variant and the parts it means; a whole title, none", () => {
  const episode = { ...film, media_type: "series", variant: "any", parts: ["s1e1"] };
  assert.deepEqual(asking(episode), { plugin: "films", media_type: "series", item_id: "7", title: "A Film", variant: "any", parts: ["s1e1"] });
  assert.deepEqual(asking(book), { plugin: "shelf", media_type: "book", item_id: "9", title: "A Book" });
});

// A downloader's `downloads` dataset, as the server answers it.
const rows = [
  { title: "Film.1903.S01E01", status: "downloading", downloaded_bytes: 12_500_000, size_bytes: 240_000_000, media_type: "series" },
  { title: "Film.1903.S01E02", status: "queued", downloaded_bytes: 0, size_bytes: 0, media_type: "series" },
  { title: "A.Book.epub", status: "queued", downloaded_bytes: 0, size_bytes: 0, media_type: "book" },
  { title: "Lost.epub", status: "failed", downloaded_bytes: 0, size_bytes: 0, media_type: "book", error: "HTTP 404" },
  { title: "Old.epub", status: "completed", downloaded_bytes: 9, size_bytes: 9, media_type: "book" },
];

test("a downloader's downloads of a media type say what each is doing, by status", () => {
  assert.equal(downloads(rows, "series"), "1 downloading (Film.1903.S01E01: 12.5 of 240.0 MB), 1 queued (Film.1903.S01E02)");
  assert.equal(downloads(rows, "book"), "1 queued (A.Book.epub), 1 failed (Lost.epub: HTTP 404), 1 completed (Old.epub)");
  assert.equal(downloads(rows, "movie"), "none");
  assert.equal(downloads(rows), "1 downloading (Film.1903.S01E01: 12.5 of 240.0 MB), 2 queued (Film.1903.S01E02, A.Book.epub), 1 failed (Lost.epub: HTTP 404), 1 completed (Old.epub)", "all of them");
  const many = Array.from({ length: 5 }, (_, i) => ({ title: `E${i}`, status: "queued", downloaded_bytes: 0 }));
  assert.equal(downloads(many), "5 queued (E0, E1, E2, ...)", "a few named");
  assert.equal(downloads([{ title: "Big", status: "downloading", downloaded_bytes: 3_000_000 }]), "1 downloading (Big: 3.0 MB)", "its size not known yet");
});

test("a title not held says where its request stands, and its media type's downloads in each downloader", () => {
  const mine = { requests: [{ plugin: "films", item_id: "7", status: "downloading", message: "Submitted 1 release(s)" }] };
  const series = { ...film, media_type: "series" };
  const downloaders = [
    { plugin: "fetcher", rows },
    { plugin: "broken", error: "HTTP 502" },
  ];
  assert.deepEqual(stuck(series, mine, downloaders), [
    "its request: downloading: Submitted 1 release(s)",
    "fetcher's series downloads: 1 downloading (Film.1903.S01E01: 12.5 of 240.0 MB), 1 queued (Film.1903.S01E02)",
    "broken's downloads: unknown (HTTP 502)",
  ]);
  assert.deepEqual(stuck(file, mine, []), ["listed by folder, nothing asked", "no downloader's downloads to read"]);
});

test("the grants approved are the loop's plugins' undecided ones", () => {
  const grants = {
    grants: [
      { consumer: "films", capability: "indexer.search", approved: null },
      { consumer: "films", capability: "download.submit", approved: true },
      { consumer: "films", capability: "release.score", approved: false },
      { consumer: "elsewhere", capability: "indexer.search", approved: null },
    ],
  };
  assert.deepEqual(pendingGrants(grants, ["films"]), [{ consumer: "films", capability: "indexer.search" }]);
});

test("a program to run isn't approved, nor a file set: what needs one approves it", () => {
  const grants = { grants: [{ consumer: "tube", capability: "runs.fetcher", approved: null }, { consumer: "tube", capability: "fetches.parts", approved: null }, { consumer: "tube", capability: "http.fetch", approved: null }] };
  assert.deepEqual(pendingGrants(grants, ["tube"]), [{ consumer: "tube", capability: "http.fetch" }]);
});

test("the grants approved are every loop plugin's: the seed's, each title's and what it needs", () => {
  assert.deepEqual(consumers({ plugins: ["asks"], titles: [film, book] }), ["asks", "films", "catalog", "shelf"]);
});

test("the grants approved are also every running plugin's, so no screen waits on an admin", () => {
  assert.deepEqual(approvable({ plugins: ["asks"], titles: [film] }, ["asks", "board"]), ["asks", "films", "catalog", "board"]);
});

test("a setting is seeded only where nothing is stored", () => {
  const views = { settings: [{ id: "profiles", stored: true }, { id: "rejectWords", stored: false }] };
  assert.deepEqual(lacking({ profiles: [1], rejectWords: "x" }, views), { rejectWords: "x" });
  assert.deepEqual(lacking({ profiles: [1] }, views), {});
});

test("a stored list is given the seed's entries it lacks, its own kept", () => {
  const views = { settings: [{ id: "sources", stored: true, value: [{ name: "Mine", url: "a" }, { name: "Old", url: "changed" }] }] };
  const seed = { sources: [{ name: "Old", url: "b" }, { name: "New", url: "c" }] };
  assert.deepEqual(lacking(seed, views), {
    sources: [{ name: "Mine", url: "a" }, { name: "Old", url: "changed" }, { name: "New", url: "c" }],
  });
  assert.deepEqual(lacking({ sources: seed.sources.slice(0, 1) }, views), {});
});

test("a list whose entries have a title, not a name, is given those it lacks too", () => {
  const views = { settings: [{ id: "projects", stored: true, value: [{ title: "Mine", repository: "me/mine" }] }] };
  const seed = { projects: [{ title: "Mine", repository: "b" }, { title: "New", repository: "c" }] };
  assert.deepEqual(lacking(seed, views), {
    projects: [{ title: "Mine", repository: "me/mine" }, { title: "New", repository: "c" }],
  });
});

test("every entry the seed gives a list has a name or a title, to tell it by", () => {
  const seed = JSON.parse(readFileSync(join(repo, "deploy", "dev", "media.json"), "utf8"));
  for (const [plugin, values] of Object.entries(seed.settings)) {
    for (const [id, value] of Object.entries(values).filter(([, v]) => Array.isArray(v))) {
      for (const e of value.filter((v) => v && typeof v === "object")) {
        assert.ok(e.name ?? e.title, `${plugin}'s ${id}: ${JSON.stringify(e)}`);
      }
    }
  }
});

test("a seeded setting is taken once the plugin reports it stored, or its environment's", () => {
  const views = (source) => ({ settings: [{ id: "profiles", stored: true, source }] });
  assert.equal(taken({ profiles: [1] }, views("default")), false, "not fetched yet");
  assert.equal(taken({ profiles: [1] }, views("stored")), true);
  assert.equal(taken({ profiles: [1] }, views("env")), true, "the environment wins");
});

test("the seed names each title's plugin, media type and title (and an id, unless it's only listed), and a bound", () => {
  const seed = JSON.parse(readFileSync(join(repo, "deploy", "dev", "media.json"), "utf8"));
  assert.ok(Number.isInteger(seed.within) && seed.within > 0, "within: seconds");
  assert.ok(seed.titles.length > 0);
  for (const t of seed.titles) {
    for (const k of ["title", "media_type", "plugin"]) assert.ok(t[k], `${t.title}: ${k}`);
    assert.ok(t.item_id === undefined || t.item_id, `${t.title}: item_id`);
    assert.ok(t.parts === undefined || (Array.isArray(t.parts) && t.parts.length), `${t.title}: parts, if any`);
  }
  // A series is asked for by the episodes its source holds: whole, it's
  // every season's, far more than the loop fetches.
  for (const t of seed.titles.filter((t) => t.media_type === "series")) assert.ok(t.parts?.length, `${t.title}: its parts`);
});

test("each open directory in the dev stack's library gives its files a cover", () => {
  const seed = JSON.parse(readFileSync(join(repo, "deploy", "dev", "media.json"), "utf8"));
  const shelved = Object.values(seed.settings).flatMap((s) => s.sources ?? []).filter((s) => s.library !== false);
  assert.ok(shelved.length > 0);
  assert.deepEqual(shelved.filter((s) => !s.cover).map((s) => s.name), []);
});

test("a title is found however many its library and the others have", async () => {
  const rows = [
    ...Array.from({ length: 3000 }, (_, n) => ({ plugin: "share", media_type: "game", title: `A ${n}` })),
    ...Array.from({ length: 1200 }, (_, n) => ({ plugin: "games", media_type: "game", title: `B ${n}` })),
    { plugin: "games", media_type: "game", title: "Znax" },
  ];
  // As the server pages: at most 500 at once.
  const api = async (_, path) => {
    const q = new URL(path, "http://server").searchParams;
    const of = rows.filter((r) => (!q.has("plugins") || r.plugin === q.get("plugins")) && r.media_type === q.get("media_types"));
    const at = Number(q.get("offset") ?? 0);
    return { total: of.length, rows: of.slice(at, at + Math.min(500, Number(q.get("limit")))) };
  };
  const games = await kept(api, "games", "game");
  assert.equal(games.length, 1201);
  assert.equal(games.at(-1).title, "Znax");
  assert.deepEqual(await kept(api, "none", "game"), []);
});

test("a setting's entry is left out only while its outside service is down", async () => {
  const views = { settings: [{ id: "channels", testable: true }, { id: "profiles" }] };
  const [up, down, wrong] = ["up", "down", "wrong"].map((name) => ({ name }));
  const says = { up: { ok: true, message: "" }, down: { ok: false, message: "feed returned HTTP 503" }, wrong: { ok: false, message: "feed returned HTTP 404" } };
  const tested = async (id, entry) => (assert.equal(id, "channels"), says[entry.name]);

  const some = await reachable({ channels: [up, down, wrong], profiles: [down] }, views, tested);
  assert.deepEqual(some.changes, { channels: [up, wrong], profiles: [down] }, "one that's wrong is stored, for the checks to find");
  assert.deepEqual(some.down, [{ id: "channels", name: "down", why: "feed returned HTTP 503" }]);

  assert.deepEqual((await reachable({ channels: [down] }, views, tested)).changes, {}, "none up: not set");

  const ours = async () => { throw new Error("POST /plugins/x/settings/channels/test: HTTP 502"); };
  assert.deepEqual((await reachable({ channels: [up] }, views, ours)).changes, { channels: [up] }, "palantarr's own failure hides nothing");

  // What's stored already is neither tested nor dropped.
  const kept = { settings: [{ id: "channels", testable: true, value: [down] }] };
  assert.deepEqual(await reachable({ channels: [down, up] }, kept, tested), { changes: { channels: [down, up] }, down: [] });
  assert.deepEqual((await reachable({ channels: [down, { ...down }] }, kept, tested)).changes, {}, "nothing new left to store");
});
