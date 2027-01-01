// What the static demo opens: the files .github/demo-media.json lists, each
// from its pinned source (an https `url`, or a `path` in this repository),
// checked, cut or packed where it says, and
// listed with whose it is in web/assets/demo/media/index.json (web/lib/demo.js
// reads it); and the files a demo screen needs that its plugin has only once
// its image is built. Built when the site is (pages.yml), never committed.
//
//   node .github/scripts/demo-media.mjs [<folder>]    default web/assets/demo/media
//
// Needs Docker, and the network for what target/demo-media/ doesn't hold
// yet, by checksum.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { crc32, deflateRawSync } from "node:zlib";
import { files } from "./demo-files.mjs";
import { AGENT, ALPINE } from "./lib/demo-covers.mjs";
import { unstalled } from "./lib/unstalled.mjs";

/** The most the site carries of it. */
export const MOST_BYTES = 25_000_000;

/** Cuts and scales: the static ffmpeg the plugins' images have. */
const FFMPEG = "mwader/static-ffmpeg:8.1@sha256:6fb848850b647688910ccf88112a96afe5ee46bcd54ee41daf875cac98b02bff";

const TRIES = 4;
const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");
const encoded = (path) => path.split("/").map(encodeURIComponent).join("/");

/** What's wrong with the list `wanted`: a source not pinned, an item whose
 *  licence isn't said, or shown, a recording of a session that doesn't say
 *  what a real one needs. */
export function problems({ items, screens }) {
  const pinned = (whose, sources) => sources.flatMap((s) => [
    ...(s.path === undefined
      ? (/^https:\/\//.test(s.url) ? [] : [`${whose}: ${s.url} isn't https`])
      : (/^(?!\/)(?!.*\.\.)[\w./-]+$/.test(s.path) ? [] : [`${whose}: ${s.path} isn't in the repository`])),
    ...(/^[0-9a-f]{64}$/.test(s.sha256) && s.size > 0 ? [] : [`${whose}: ${s.path ?? s.url} has no size and sha256`]),
  ]);
  return [
    ...items.flatMap((i) => [
      ...["licence", "note", "page", "name", "content_type"].filter((k) => !i[k]).map((k) => `${i.id}: no ${k}`),
      ...(i.sources.length > 1 && !i.pack ? [`${i.id}: more than one file, and not packed`] : []),
      ...(i.recording && !i.recording.needs ? [`${i.id}: a recording, and not said what it needs for real`] : []),
      ...(i.recording && !i.asset_types?.length ? [`${i.id}: a recording, and no asset_types`] : []),
      ...pinned(i.id, i.sources),
    ]),
    ...screens.flatMap((s) => [...(s.notice ? [] : [`${s.plugin}: no notice`]), ...pinned(s.plugin, s.sources)]),
  ];
}

/** A ZIP of `entries` (`{ name, bytes }`), in order, each compressed where
 *  that makes it smaller: an EPUB's `mimetype`, first, is stored so. */
export function zip(entries) {
  const locals = [];
  const central = [];
  let offset = 0;
  for (const { name, bytes } of entries) {
    const packed = deflateRawSync(bytes);
    const [method, body] = packed.length < bytes.length ? [8, packed] : [0, bytes];
    const named = Buffer.from(name);
    // What a local header and its central one both say: version 2.0, UTF-8
    // names, the method, no time (1 January 1980), and the sizes.
    const both = Buffer.alloc(26);
    both.writeUInt16LE(20, 0);
    both.writeUInt16LE(0x0800, 2);
    both.writeUInt16LE(method, 4);
    both.writeUInt16LE(0x21, 8);
    both.writeUInt32LE(crc32(bytes), 10);
    both.writeUInt32LE(body.length, 14);
    both.writeUInt32LE(bytes.length, 18);
    both.writeUInt16LE(named.length, 22);
    const rest = Buffer.alloc(14);
    rest.writeUInt32LE(offset, 10);
    locals.push(Buffer.from("PK\x03\x04"), both, named, body);
    central.push(Buffer.from("PK\x01\x02\x14\x00"), both, rest, named);
    offset += 30 + named.length + body.length;
  }
  const directory = Buffer.concat(central);
  const end = Buffer.alloc(22);
  end.write("PK\x05\x06", "latin1");
  end.writeUInt16LE(entries.length, 8);
  end.writeUInt16LE(entries.length, 10);
  end.writeUInt32LE(directory.length, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...locals, directory, end]);
}

/** What `image` makes of `bytes`, by `args`, in a folder of its own: they
 *  are its `in`, and `made(folder)` reads what's left there. */
function contained(image, options, args, bytes, made) {
  const dir = mkdtempSync(join(tmpdir(), "demo-media-"));
  try {
    writeFileSync(join(dir, "in"), bytes);
    execFileSync("docker", ["run", "--rm", ...options, "-v", `${dir}:/w`, "-w", "/w", image, ...args], { stdio: ["ignore", "inherit", "inherit"] });
    return made(dir);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

/** `bytes` through ffmpeg with `args`, as the format `name` says. */
const cut = (bytes, args, name) =>
  contained(FFMPEG, ["--network", "none"], ["-v", "error", "-i", "in", ...args, `out-${name}`], bytes, (dir) => readFileSync(join(dir, `out-${name}`)));

/** A 7z archive's files, as `zip` takes them; its folder left to whoever
 *  runs this, for them to clear. */
const unpack = (bytes) =>
  contained(ALPINE, [], ["sh", "-c", "apk add -q --no-cache 7zip && 7z x -oout in >/dev/null && chown -R \"$(stat -c %u:%g .)\" out"], bytes, (dir) =>
    files(join(dir, "out")).map((name) => ({ name, bytes: readFileSync(join(dir, "out", name)) })));

const TOOLS = { fetch: (...a) => fetch(...a), wait: (ms) => new Promise((r) => { setTimeout(r, ms); }), cut, unpack };

/** `source`'s bytes, as pinned: `repo`'s own, or fetched. */
async function sourced(source, { repo, cache, tools }) {
  if (source.path === undefined) return fetched(source, cache, tools);
  const bytes = readFileSync(join(repo, source.path));
  if (bytes.length !== source.size || sha256(bytes) !== source.sha256) {
    throw new Error(`${source.path}: isn't what was pinned (${bytes.length} bytes, ${sha256(bytes)})`);
  }
  return bytes;
}

/** `source`'s bytes, as pinned: kept in `cache` by checksum, or fetched. */
async function fetched({ url, size, sha256: pinned }, cache, { fetch, wait }) {
  const kept = join(cache, pinned);
  if (existsSync(kept)) {
    const bytes = readFileSync(kept);
    if (sha256(bytes) === pinned) return bytes;
  }
  let why;
  for (let n = 0; n < TRIES; n++) {
    if (n) await wait(2000 * 2 ** n);
    try {
      const { ok, status, bytes } = await unstalled(url, { headers: { "user-agent": AGENT } }, { fetch });
      if (!ok) throw new Error(`HTTP ${status}`);
      if (bytes.length !== size || sha256(bytes) !== pinned) {
        why = new Error(`isn't what was pinned (${bytes.length} bytes, ${sha256(bytes)})`);
        break;
      }
      writeFileSync(kept, bytes);
      return bytes;
    } catch (err) {
      why = err;
    }
  }
  throw new Error(`${url}: ${why.message}`, { cause: why });
}

/** Builds `wanted` into `out`, whole or not at all: how many bytes. */
export async function build(wanted, { out, cache, repo = ".", tools = TOOLS }) {
  const wrong = problems(wanted);
  if (wrong.length) throw new Error(wrong.join("\n"));
  mkdirSync(cache, { recursive: true });
  const building = `${out}.building`;
  rmSync(building, { recursive: true, force: true });
  mkdirSync(building, { recursive: true });
  let bytes = 0;
  const write = (path, body) => {
    mkdirSync(dirname(join(building, path)), { recursive: true });
    writeFileSync(join(building, path), body);
    bytes += body.length;
  };
  const index = { items: {}, ui: [] };
  for (const { plugin, media_type, id, name, content_type, note, asset_types, recording, cut, pack, sources } of wanted.items) {
    const parts = [];
    for (const source of sources) {
      const whole = await sourced(source, { repo, cache, tools });
      parts.push({ name: source.as, bytes: cut ? await tools.cut(whole, cut, source.as || name) : whole });
    }
    const body = pack ? zip(parts) : parts[0].bytes;
    const path = `${plugin}/${media_type}/${id}/${name}`;
    write(path, body);
    index.items[`${plugin}:${media_type}:${id}`] = {
      note,
      ...(asset_types ? { asset_types } : {}),
      // A recording stands for opening the item: it isn't its file.
      assets: recording ? [] : [{ id: name, filename: name, role: "primary", content_type, size_bytes: body.length, file: encoded(path) }],
      ...(recording ? { recording: { file: encoded(path), ...recording } } : {}),
    };
  }
  for (const { plugin, sources, notice } of wanted.screens) {
    for (const source of sources) {
      const whole = await sourced(source, { repo, cache, tools });
      // The browser unpacks a ZIP itself, and no 7z.
      write(`ui/${plugin}/${source.as}`, source.as_zip ? zip(await tools.unpack(whole)) : whole);
      index.ui.push(`${plugin}/${source.as}`);
    }
    write(`ui/${plugin}/NOTICE`, Buffer.from(`${notice.join("\n")}\n`));
  }
  if (bytes > MOST_BYTES) throw new Error(`${bytes} bytes: over the ${MOST_BYTES / 1e6} MB the site carries`);
  writeFileSync(join(building, "index.json"), `${JSON.stringify(index, null, 2)}\n`);
  rmSync(out, { recursive: true, force: true });
  try {
    renameSync(building, out);
  } catch {
    // Windows holds a folder just written: copied instead.
    cpSync(building, out, { recursive: true });
    rmSync(building, { recursive: true, force: true });
  }
  return { bytes, index };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  process.chdir(join(dirname(fileURLToPath(import.meta.url)), "..", ".."));
  const wanted = JSON.parse(readFileSync(".github/demo-media.json", "utf8"));
  const out = process.argv[2] || "web/assets/demo/media";
  const { bytes, index } = await build(wanted, { out, cache: "target/demo-media" });
  for (const [key, { assets: [asset], recording }] of Object.entries(index.items)) {
    console.log(`${key}: ${asset ? `${asset.filename}, ${asset.size_bytes} bytes` : `a recording, ${recording.file}`}`);
  }
  console.log(`ok   ${Object.keys(index.items).length} items to open and ${index.ui.length} screen files in ${out}, ${bytes} bytes`);
}
