// The demo plugins' covers: each demo plugin item's cover, as its catalogue
// (plugins/<dir>/data/catalogue.json) names it, fetched from a listed
// source, scaled to a thumbnail and written to the plugin's
// covers/<type>/<id>.jpg with its credit beside it (.jpg.json): the plugin
// compiles it in and serves it as `GET /v1/images/cover/<type>/<id>.jpg`,
// never fetching. The static demo's copy of what the plugin serves is
// web/assets/demo/images/<plugin>/<ref>. Item 32's rule: art only where its
// licence allows redistribution, credited.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { unstalled } from "./unstalled.mjs";

/** Where a cover may come from, and the licences each is listed for: a
 *  source page saying the image itself is in the public domain or openly
 *  licensed; one that changes, at a `pinned` address. */
export const SOURCES = [
  // Wikimedia Commons: each file's page states its licence.
  { prefix: "https://upload.wikimedia.org/wikipedia/commons/", licences: ["Public domain", "Public domain in the US", "CC BY 3.0", "CC BY 4.0", "GPL-2.0"] },
  // English Wikipedia's own uploads: public domain in the US only.
  { prefix: "https://upload.wikimedia.org/wikipedia/en/", licences: ["Public domain in the US"] },
  // The Internet Archive: only what the cover's page says is public domain
  // (an audiobook catalogue's own cover art).
  { prefix: "https://archive.org/download/", licences: ["Public domain"] },
  // A project's own art, in its repository at a commit whose page says the
  // art's licence.
  {
    prefix: "https://raw.githubusercontent.com/",
    pinned: /^[^/]+\/[^/]+\/[0-9a-f]{40}\//,
    licences: ["CC0 1.0", "CC BY 4.0", "CC BY-SA 4.0", "GPL-3.0"],
  },
];

/** The static demo's copy of plugin images, from the repo root. */
const IMAGES = "web/assets/demo/images";

/** The thumbnail's bounds, in pixels: a cover's in the library's grid. */
export const THUMBNAIL = "200x300";

/** Scales with ImageMagick in a pinned Alpine container (nothing installed
 *  on the machine): an image in, a stripped JPEG thumbnail out. */
export const ALPINE = "alpine:3@sha256:69447917796609cfd4bc55d0e4989e311549510ca3c5ee4eb768e25dce5f78bc";

/** Who's asking, as Wikimedia asks automated clients to say. */
export const AGENT = "palantarr-demo-files/1 (https://github.com/palantarr/palantarr)";

/** Throws unless `cover`'s source is listed, for its licence, and it names
 *  the page saying so and whom to credit. */
export function allowed(cover) {
  const source = SOURCES.find((s) => String(cover.source).startsWith(s.prefix));
  if (!source) throw new Error(`${cover.source}: not a listed source (.github/scripts/lib/demo-covers.mjs)`);
  if (source.pinned && !source.pinned.test(cover.source.slice(source.prefix.length))) throw new Error(`${cover.source}: not at a commit`);
  if (!source.licences.includes(cover.licence)) {
    throw new Error(`${cover.source}: "${cover.licence}" isn't a licence listed for ${source.prefix}`);
  }
  if (!/^https:\/\//.test(cover.page || "")) throw new Error(`${cover.source}: names no page saying its licence`);
  if (!cover.credit) throw new Error(`${cover.source}: credits no one`);
}

/** `image` as the server answers a plugin's (`plugin-image:<ref>` is its
 *  `/api/v1/plugins/<plugin>/images/<ref>`); anything else as it is. */
export function servedImage(plugin, image) {
  if (typeof image !== "string" || !image.startsWith("plugin-image:")) return image;
  const ref = image.slice("plugin-image:".length).split("/").filter(Boolean).map(encodeURIComponent).join("/");
  return `/api/v1/plugins/${encodeURIComponent(plugin)}/images/${ref}`;
}

/** Every entry of a catalogue's lists (`books`, `works`, ...). */
const entries = (catalogue) => Object.values(catalogue).filter(Array.isArray).flat();

/** The covers `items` (the demo's library and search) show of the demo
 *  plugins' (`catalogues`, by plugin: its folder and catalogue): each once,
 *  with its plugin's folder, its catalogue's cover and the plugin image it's
 *  served as. */
export function coversOf(items, catalogues) {
  const out = new Map();
  for (const i of items) {
    const { dir, catalogue } = catalogues[i.plugin] || {};
    const prefix = `/api/v1/plugins/${encodeURIComponent(i.plugin)}/images/`;
    if (!catalogue || typeof i.image !== "string" || !i.image.startsWith(prefix)) continue;
    const segments = i.image.slice(prefix.length).split("?")[0].split("/").map(decodeURIComponent);
    if (segments.some((s) => ["", ".", ".."].includes(s))) throw new Error(`${i.plugin} ${i.id}: ${i.image} isn't a path within its images`);
    const ref = segments.join("/");
    if (segments[0] !== "cover" || segments.length !== 3) throw new Error(`${i.plugin} ${i.id}: ${i.image} isn't a cover (cover/<type>/<id>.jpg)`);
    const entry = entries(catalogue).find((e) => e.id === i.id && (e.media_type ?? i.media_type) === i.media_type);
    if (!entry?.cover) throw new Error(`${i.plugin} ${i.media_type} ${i.id} has an image but its catalogue no cover`);
    out.set(`${i.plugin}/${ref}`, { plugin: i.plugin, dir, ref, title: i.title, cover: entry.cover });
  }
  return [...out.values()];
}

const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");
/** Where `w`'s plugin keeps its thumbnail (`cover/<type>/<id>.jpg` is
 *  `covers/<type>/<id>.jpg`), and the static demo's copy. */
const at = (root, w) => join(root, "plugins", w.dir, "covers", ...w.ref.split("/").slice(1));
const copyOf = (root, w) => join(root, IMAGES, w.plugin, ...w.ref.split("/"));
const shown = (root, path) => relative(root, path).split("\\").join("/");

/** The credit written beside `w`'s thumbnail. */
const credit = (w, bytes) => ({ title: w.title, ...pick(w.cover), sha256: sha256(bytes) });
const pick = ({ source, page, licence, credit }) => ({ source, page, licence, credit });

/** Fetches `w`'s cover from its listed source, scales it (`scale`) and
 *  writes the thumbnail and its credit to its plugin's covers/. */
export async function writeCover(root, w, { fetch = globalThis.fetch, scale = thumbnail } = {}) {
  allowed(w.cover);
  const res = await unstalled(w.cover.source, { headers: { "user-agent": AGENT } }, { fetch });
  if (!res.ok) throw new Error(`${w.cover.source}: HTTP ${res.status}`);
  const type = res.headers.get("content-type") || "";
  if (!type.startsWith("image/")) throw new Error(`${w.cover.source}: not an image: ${type || "no type"}`);
  const thumb = Buffer.from(await scale(res.bytes));
  const path = at(root, w);
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, thumb);
  writeFileSync(`${path}.json`, `${JSON.stringify(credit(w, thumb), null, 2)}\n`);
}

/** What's wrong with `w`'s thumbnail, else null: missing, its credit not
 *  the catalogue's, or its bytes not those its credit records. */
function staleCover(root, w) {
  const path = at(root, w);
  if (!existsSync(path) || !existsSync(`${path}.json`)) return `${shown(root, path)}: missing`;
  const { sha256: recorded, title: _title, ...said } = JSON.parse(readFileSync(`${path}.json`, "utf8"));
  if (JSON.stringify(said) !== JSON.stringify(pick(w.cover))) return `${shown(root, path)}: its credit isn't the catalogue's`;
  if (recorded !== sha256(readFileSync(path))) return `${shown(root, path)}: not the thumbnail its credit records`;
  return null;
}

/** Writes those of `wanted` that are missing or stale ([`writeCover`]):
 *  the ones it wrote. */
export async function refreshCovers(root, wanted, tools) {
  const written = [];
  for (const w of wanted.filter((w) => staleCover(root, w))) {
    await writeCover(root, w, tools);
    written.push(w);
  }
  return written;
}

/** Copies each of `wanted`'s thumbnails to the static demo, where it
 *  isn't already the plugin's: the copies it wrote. */
export function copyCovers(root, wanted) {
  const written = [];
  for (const w of wanted) {
    const copy = copyOf(root, w);
    if (existsSync(copy) && readFileSync(copy).equals(readFileSync(at(root, w)))) continue;
    mkdirSync(dirname(copy), { recursive: true });
    copyFileSync(at(root, w), copy);
    written.push(shown(root, copy));
  }
  return written;
}

/** What's wrong with the demo's covers for `wanted`: a thumbnail missing,
 *  its credit not the catalogue's, its bytes not those its credit records,
 *  the static demo's copy not the plugin's, or either kept for no item. */
export function staleCovers(root, wanted) {
  const problems = wanted.map((w) => staleCover(root, w)).filter(Boolean);
  for (const w of wanted.filter((w) => !staleCover(root, w))) {
    const copy = copyOf(root, w);
    const why = !existsSync(copy) ? "missing" : !readFileSync(copy).equals(readFileSync(at(root, w))) ? "not the plugin's" : null;
    if (why) problems.push(`${shown(root, copy)}: ${why}`);
  }
  const kept = new Set(wanted.flatMap((w) => [at(root, w), copyOf(root, w)]));
  const plugins = join(root, "plugins");
  const folders = [
    ...(existsSync(plugins) ? readdirSync(plugins).map((d) => join(plugins, d, "covers")) : []),
    join(root, IMAGES),
  ].filter(existsSync);
  for (const folder of folders) {
    for (const e of readdirSync(folder, { recursive: true, withFileTypes: true })) {
      const path = join(e.parentPath, e.name);
      if (e.isFile() && !e.name.endsWith(".json") && !kept.has(path)) problems.push(`${shown(root, path)}: no demo item has it`);
    }
  }
  return problems;
}

/** `bytes` (an image) as a JPEG thumbnail within THUMBNAIL, by ImageMagick
 *  in a throwaway container. */
export async function thumbnail(bytes) {
  const script = `apk add -q --no-cache imagemagick imagemagick-jpeg imagemagick-svg >/dev/null && magick - -background white -flatten -auto-orient -strip -thumbnail '${THUMBNAIL}>' -quality 72 -interlace JPEG jpg:-`;
  return execFileSync("docker", ["run", "--rm", "-i", ALPINE, "sh", "-c", script], { input: bytes, maxBuffer: 64 << 20 });
}
