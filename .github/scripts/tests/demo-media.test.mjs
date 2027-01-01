// The demo's media (demo-media.mjs): built from .github/demo-media.json's
// pinned sources, each checked. Run with
// `node --test .github/scripts/tests/*.test.mjs`.
import { test } from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { existsSync, mkdtempSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { openZip } from "../../../crates/zip-js/zip.js";
import { build, MOST_BYTES, problems, zip } from "../demo-media.mjs";

const wanted = JSON.parse(readFileSync(".github/demo-media.json", "utf8"));
const sha256 = (text) => createHash("sha256").update(text).digest("hex");
const source = (name, text, over) => ({ url: `https://media.example/${name}`, size: Buffer.byteLength(text), sha256: sha256(text), ...over });
const item = (over) => ({
  plugin: "demo-books", media_type: "book", id: "b1", name: "a book.txt", content_type: "text/plain",
  note: "Opens here: a book.", licence: "Public domain", page: "https://media.example/", sources: [source("a", "text")], ...over,
});

/** A builder over made-up sources: what it fetched, and where it built. */
function rig(texts, over) {
  const root = mkdtempSync(join(tmpdir(), "demo-media-"));
  const fetched = [];
  const fetch = async (url) => {
    fetched.push(url);
    const text = texts[url.split("/").pop()];
    return text === undefined ? new Response("", { status: 404 }) : new Response(text);
  };
  const tools = { fetch, wait: async () => {}, cut: async (bytes, args) => Buffer.from(`${args.join(" ")}:${bytes}`), ...over };
  return { root, fetched, tools, out: join(root, "out"), cache: join(root, "cache") };
}

test("each item's media is pinned by size and checksum, and its licence said and shown", () => {
  assert.deepEqual(problems(wanted), []);
  const bad = item({ licence: "", note: "", sources: [{ url: "http://media.example/a", size: 4, sha256: "abc" }] });
  const said = problems({ items: [bad, item({ id: "b2", sources: [source("a", "x"), source("b", "y")] })], screens: [] }).join("\n");
  for (const what of [/b1: no licence/, /b1: no note/, /b1: .*isn't https/, /b1: .*sha256/, /b2: more than one file, and not packed/]) assert.match(said, what);
  const untold = item({ recording: {}, sources: [source("a", "x")] });
  assert.deepEqual(problems({ items: [untold], screens: [] }), ["b1: a recording, and not said what it needs for real", "b1: a recording, and no asset_types"]);
  const kept = { path: "../else.webm", size: 4, sha256: sha256("text") };
  assert.deepEqual(problems({ items: [item({ sources: [kept] })], screens: [] }), ["b1: ../else.webm isn't in the repository"]);
});

test("what's opened is in the demo's library, one of each media type that has a viewer", () => {
  const { items } = JSON.parse(readFileSync("web/assets/demo/library.json", "utf8"));
  const { viewers } = JSON.parse(readFileSync("web/assets/demo/contributions.json", "utf8"));
  for (const i of wanted.items) {
    const at = `${i.plugin}:${i.media_type}:${i.id}`;
    assert.ok(items.some((l) => l.available && `${l.plugin}:${l.media_type}:${l.id}` === at), `${at} is held`);
    const opens = i.asset_types?.[0] || i.content_type;
    const viewer = viewers.find((v) => v.accepts.includes(opens) || v.accepts.includes(`${opens.split("/")[0]}/*`));
    assert.ok(viewer, `${at}: something opens ${opens}`);
    assert.equal(viewer.open.kind === "session", !!i.recording, `${at}: only a session is shown by a recording`);
  }
  const types = new Set(items.filter((i) => i.plugin.startsWith("demo-") && i.plugin !== "demo-sessions").map((i) => i.media_type));
  assert.deepEqual([...new Set(wanted.items.map((i) => i.media_type))].sort(), [...types].sort());
});

test("an item's file is fetched once, checked, and listed with its note", async () => {
  const r = rig({ a: "text" });
  const { bytes } = await build({ items: [item()], screens: [] }, r);
  assert.equal(bytes, 4);
  const index = JSON.parse(readFileSync(join(r.out, "index.json"), "utf8"));
  assert.deepEqual(index.items, {
    "demo-books:book:b1": {
      note: "Opens here: a book.",
      assets: [{ id: "a book.txt", filename: "a book.txt", role: "primary", content_type: "text/plain", size_bytes: 4, file: "demo-books/book/b1/a%20book.txt" }],
    },
  });
  assert.equal(readFileSync(join(r.out, "demo-books/book/b1/a book.txt"), "utf8"), "text");
  await build({ items: [item()], screens: [] }, r);
  assert.equal(r.fetched.length, 1, "kept by its checksum");
});

test("a recording of a session is listed as one, not as a file of the item; its source may be in the repository", async () => {
  const r = rig({});
  const own = join(r.root, "own.webm");
  writeFileSync(own, "clip");
  const recorded = item({ name: "a disc.webm", asset_types: ["application/x-example-disc"], recording: { needs: "A server." }, sources: [{ path: "own.webm", size: 4, sha256: sha256("clip") }] });
  await build({ items: [recorded], screens: [] }, { ...r, repo: r.root });
  assert.deepEqual(JSON.parse(readFileSync(join(r.out, "index.json"), "utf8")).items["demo-books:book:b1"], {
    note: "Opens here: a book.", asset_types: ["application/x-example-disc"], assets: [], recording: { file: "demo-books/book/b1/a%20disc.webm", needs: "A server." },
  });
  assert.deepEqual(r.fetched, []);
  writeFileSync(own, "else");
  await assert.rejects(build({ items: [recorded], screens: [] }, { ...r, repo: r.root }), /own\.webm: isn't what was pinned/);
});

test("a source that isn't what was pinned is refused, one kept but damaged fetched again", async () => {
  const other = rig({ a: "evil" });
  await assert.rejects(build({ items: [item()], screens: [] }, other), /isn't what was pinned/);
  assert.ok(!existsSync(other.out), "nothing half built");
  const r = rig({ a: "text" });
  await build({ items: [item()], screens: [] }, r);
  writeFileSync(join(r.cache, sha256("text")), "torn");
  await build({ items: [item()], screens: [] }, r);
  assert.equal(r.fetched.length, 2);
});

test("a source that doesn't answer is asked again, then said", async () => {
  const r = rig({});
  await assert.rejects(build({ items: [item()], screens: [] }, r), /media\.example\/a: HTTP 404/);
  assert.equal(r.fetched.length, 4);
});

test("a source is cut, and several are packed in one file in order", async () => {
  const r = rig({ a: "one", b: "two" });
  const sources = [source("a", "one", { as: "mimetype" }), source("b", "two", { as: "in/2.txt" })];
  await build({ items: [item({ name: "b.epub", pack: true, sources }), item({ id: "b2", cut: ["-an"], sources: [source("a", "one")] })], screens: [] }, r);
  assert.equal(readFileSync(join(r.out, "demo-books/book/b2/a book.txt"), "utf8"), "-an:one");
  const packed = readFileSync(join(r.out, "demo-books/book/b1/b.epub"));
  assert.equal(packed.subarray(30, 41).toString(), "mimetypeone", "first, and as it is");
  const archive = openZip(new Uint8Array(packed));
  assert.deepEqual(archive.entries.map((e) => e.name), ["mimetype", "in/2.txt"]);
});

test("a packed file's text is compressed, and reads back", async () => {
  const text = "again and again ".repeat(100);
  const packed = zip([{ name: "a.txt", bytes: Buffer.from(text) }]);
  assert.ok(packed.length < text.length);
  const archive = openZip(new Uint8Array(packed));
  assert.equal(new TextDecoder().decode(await archive.readEntry(archive.entries[0])), text);
});

test("a screen's files are pinned as its plugin pins them, and say whose they are", () => {
  for (const { plugin, sources } of wanted.screens) {
    const dir = `plugins/${plugin}`;
    const pins = readdirSync(dir).filter((f) => /\.(sha256|txt)$/.test(f)).map((f) => readFileSync(join(dir, f), "utf8")).join("\n");
    for (const s of sources.filter((s) => !s.licence)) assert.ok(pins.includes(s.sha256), `${plugin}: ${s.as} is the version it runs`);
  }
});

test("a screen's files are served as its own, a 7z as a ZIP, with a notice", async () => {
  const r = rig({ a: "js", b: "7z" }, { unpack: async (bytes) => [{ name: "core.js", bytes: Buffer.from(`from ${bytes}`) }] });
  const sources = [source("a", "js", { as: "data/a.js" }), source("b", "7z", { as: "data/b.data", as_zip: true })];
  await build({ items: [], screens: [{ plugin: "p", notice: ["Whose", "it is"], sources }] }, r);
  assert.deepEqual(JSON.parse(readFileSync(join(r.out, "index.json"), "utf8")).ui, ["p/data/a.js", "p/data/b.data"]);
  assert.equal(readFileSync(join(r.out, "ui/p/data/a.js"), "utf8"), "js");
  assert.equal(readFileSync(join(r.out, "ui/p/NOTICE"), "utf8"), "Whose\nit is\n");
  const archive = openZip(new Uint8Array(readFileSync(join(r.out, "ui/p/data/b.data"))));
  assert.deepEqual(archive.entries.map((e) => e.name), ["core.js"]);
});

test("more than the site should carry is refused", async () => {
  const r = rig({ a: "text" }, { cut: async () => Buffer.alloc(MOST_BYTES + 1) });
  await assert.rejects(build({ items: [item({ cut: ["x"] })], screens: [] }, r), /over the 25 MB/);
});
