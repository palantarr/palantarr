// The demo plugins' covers: each demo item's open cover, fetched
// from a listed source, scaled to a thumbnail and kept in its plugin's
// covers/ with its credit beside it (the plugin serves it from there), and
// copied to web/assets/demo/images/ for the static demo; anything else
// refused, and a missing, stale or stray one found.
import { test } from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdtempSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { allowed, copyCovers, coversOf, refreshCovers, servedImage, staleCovers, writeCover } from "../lib/demo-covers.mjs";

const COMMONS = "https://upload.wikimedia.org/wikipedia/commons/a/ab/Poster.jpg";
const cover = (over = {}) => ({
  source: COMMONS,
  page: "https://commons.wikimedia.org/wiki/File:Poster.jpg",
  licence: "Public domain",
  credit: "A poster (1910)",
  ...over,
});
const wanted = (over = {}) => ({ plugin: "demo-films", dir: "films", ref: "cover/movie/f1.jpg", title: "Frankenstein", cover: cover(over) });
/** Where the plugin keeps `wanted()`'s thumbnail, and the static demo's copy. */
const KEPT = "plugins/films/covers/movie/f1.jpg";
const COPY = "web/assets/demo/images/demo-films/cover/movie/f1.jpg";

/** A demo's root, with its `web/assets/demo/` made. */
function root() {
  const dir = mkdtempSync(join(tmpdir(), "covers-"));
  mkdirSync(join(dir, "web", "assets", "demo"), { recursive: true });
  return dir;
}

/** Fetches answering `bytes`, scaling to `thumb`, each call recorded. */
function tools(bytes = Buffer.from("full-size"), thumb = Buffer.from("thumb")) {
  const asked = [];
  return {
    asked,
    fetch: async (url) => {
      asked.push(url);
      return new Response(bytes, { status: 200, headers: { "content-type": "image/jpeg" } });
    },
    scale: async (b) => {
      assert.deepEqual(Buffer.from(b), bytes, "scales what was fetched");
      return thumb;
    },
  };
}

test("a source not on the list is refused, and a listed one with a licence it isn't listed for", () => {
  assert.doesNotThrow(() => allowed(cover()));
  assert.throws(() => allowed(cover({ source: "https://example.com/Poster.jpg" })), /not a listed source/);
  assert.throws(() => allowed(cover({ source: "http://upload.wikimedia.org/wikipedia/commons/a/ab/P.jpg" })), /not a listed source/);
  assert.throws(() => allowed(cover({ source: "https://upload.wikimedia.org.example/wikipedia/commons/P.jpg" })), /not a listed source/);
  assert.throws(() => allowed(cover({ licence: "CC BY-SA 4.0" })), /isn't a licence listed for/);
  assert.throws(() => allowed(cover({ page: "" })), /names no page/);
  assert.throws(() => allowed(cover({ credit: "" })), /credits no one/);
});

test("a repository's own art is taken at a commit alone", () => {
  const art = (ref, licence = "CC BY 4.0") => cover({ source: `https://raw.githubusercontent.com/someone/game/${ref}/title.png`, licence });
  assert.doesNotThrow(() => allowed(art("0123456789abcdef0123456789abcdef01234567")));
  assert.throws(() => allowed(art("main")), /not at a commit/);
  assert.throws(() => allowed(art("0123456789abcdef0123456789abcdef01234567", "CC BY-NC-SA 4.0")), /isn't a licence listed for/);
});

test("a cover is fetched from its source, scaled, and written to its plugin's covers/ with its credit beside it", async () => {
  const dir = root();
  const t = tools();
  await writeCover(dir, wanted(), t);
  assert.deepEqual(t.asked, [COMMONS]);
  const at = join(dir, KEPT);
  assert.equal(readFileSync(at, "utf8"), "thumb");
  const credit = JSON.parse(readFileSync(`${at}.json`, "utf8"));
  const sha256 = createHash("sha256").update("thumb").digest("hex");
  assert.deepEqual(credit, { title: "Frankenstein", ...cover(), sha256 });
  assert.deepEqual(staleCovers(dir, [wanted()]), [`${COPY}: missing`], "not yet the demo's");
  assert.deepEqual(copyCovers(dir, [wanted()]), [COPY]);
  assert.equal(readFileSync(join(dir, COPY), "utf8"), "thumb", "the plugin's, for the static demo");
  assert.deepEqual(staleCovers(dir, [wanted()]), []);
  assert.deepEqual(copyCovers(dir, [wanted()]), [], "already the plugin's");
});

test("the static demo's copy of a cover is the plugin's, and one no item has is stray", async () => {
  const dir = root();
  await writeCover(dir, wanted(), tools());
  copyCovers(dir, [wanted()]);
  writeFileSync(join(dir, COPY), "edited");
  assert.deepEqual(staleCovers(dir, [wanted()]), [`${COPY}: not the plugin's`]);
  copyCovers(dir, [wanted()]);
  const stray = "web/assets/demo/images/demo-films/cover/movie/f9.jpg";
  writeFileSync(join(dir, stray), "stray");
  assert.deepEqual(staleCovers(dir, [wanted()]), [`${stray}: no demo item has it`]);
});

test("an unlisted cover is never fetched", async () => {
  const dir = root();
  const t = tools();
  await assert.rejects(writeCover(dir, wanted({ source: "https://example.com/x.jpg" }), t), /not a listed source/);
  assert.deepEqual(t.asked, []);
});

test("a source that doesn't answer an image is said, and nothing written", async () => {
  const dir = root();
  const fetch = async () => new Response("<html>", { status: 200, headers: { "content-type": "text/html" } });
  await assert.rejects(writeCover(dir, wanted(), { fetch, scale: async (b) => b }), /not an image: text\/html/);
  const gone = async () => new Response("", { status: 404 });
  await assert.rejects(writeCover(dir, wanted(), { fetch: gone, scale: async (b) => b }), /HTTP 404/);
  assert.deepEqual(staleCovers(dir, [wanted()]), [`${KEPT}: missing`]);
});

test("a missing, changed or edited thumbnail is stale, and one no item has is too", async () => {
  const dir = root();
  const at = KEPT;
  assert.deepEqual(staleCovers(dir, [wanted()]), [`${at}: missing`]);
  await writeCover(dir, wanted(), tools());
  copyCovers(dir, [wanted()]);
  assert.deepEqual(staleCovers(dir, [wanted({ source: COMMONS.replace("Poster", "Other") })]), [`${at}: its credit isn't the catalogue's`]);
  assert.deepEqual(staleCovers(dir, [wanted({ licence: "Public domain in the US" })]), [`${at}: its credit isn't the catalogue's`]);
  writeFileSync(join(dir, at), "edited");
  assert.deepEqual(staleCovers(dir, [wanted()]), [`${at}: not the thumbnail its credit records`], "its copy, once it's right");
  assert.deepEqual(staleCovers(dir, []), [`${at}: no demo item has it`, `${COPY}: no demo item has it`]);
});

test("a plugin-served image is the server's path to it; anything else as it is", () => {
  assert.equal(servedImage("demo-books", "plugin-image:cover/book/b 2.jpg"), "/api/v1/plugins/demo-books/images/cover/book/b%202.jpg");
  assert.equal(servedImage("demo-books", "https://art.example/a.jpg"), "https://art.example/a.jpg");
  assert.equal(servedImage("demo-books", undefined), undefined);
});

test("a demo item's image names its cover, found in its plugin's catalogue and kept in its folder", () => {
  const catalogues = {
    "demo-films": {
      dir: "films",
      catalogue: { works: [{ id: "f1", media_type: "movie", title: "Frankenstein", cover: cover() }, { id: "f2", media_type: "movie" }] },
    },
  };
  const item = (over) => ({ plugin: "demo-films", media_type: "movie", id: "f1", title: "Frankenstein", ...over });
  const items = [
    item({ image: "/api/v1/plugins/demo-films/images/cover/movie/f1.jpg" }),
    item({ image: "/api/v1/plugins/demo-films/images/cover/movie/f1.jpg" }), // search has it too
    item({ id: "f2" }),
    { plugin: "films-elsewhere", media_type: "movie", id: "1", image: "/api/v1/plugins/films-elsewhere/images/p.jpg" },
  ];
  assert.deepEqual(coversOf(items, catalogues), [wanted()]);
  assert.throws(() => coversOf([item({ id: "f2", image: "/api/v1/plugins/demo-films/images/cover/movie/f2.jpg" })], catalogues), /f2 has an image but its catalogue no cover/);
});

test("only a missing or stale cover is fetched again", async () => {
  const dir = root();
  const other = { ...wanted(), ref: "cover/movie/f2.jpg", title: "Nosferatu" };
  const t = tools();
  assert.deepEqual(await refreshCovers(dir, [wanted(), other], t), [wanted(), other]);
  assert.equal(t.asked.length, 2);
  assert.deepEqual(await refreshCovers(dir, [wanted(), other], t), [], "both fresh");
  const moved = wanted({ credit: "A poster (Edison, 1910)" });
  assert.deepEqual(await refreshCovers(dir, [moved, other], t), [moved]);
  assert.equal(t.asked.length, 3);
});

test("each library of media in the static demo shows a cover", () => {
  const { items } = JSON.parse(readFileSync(new URL("../../../web/assets/demo/library.json", import.meta.url), "utf8"));
  const types = (some) => [...new Set(some.map((i) => i.media_type))].sort();
  // A program's screen isn't media, and has no cover.
  const media = items.filter((i) => i.media_type !== "demo-screen");
  assert.deepEqual(types(media.filter((i) => i.image)), types(media));
});
