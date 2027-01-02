// Pins a release to the digests its tag has: the compose.yaml and the
// .env.example it ships, its charts' values, and the registry index its
// images carry (its default plugins are installed from it), with what the
// registries it names (palantarr's plugin repositories') released last.
//   node .github/scripts/pin-digests.mjs compose.yaml 1.2.0 > dist/compose.yaml
//   node .github/scripts/pin-digests.mjs .env.example 1.2.0 > dist/.env.example
//   node .github/scripts/pin-digests.mjs --chart values.yaml 1.2.0 ghcr.io/o server web ...
//   node .github/scripts/pin-digests.mjs --index registry/index.yaml 1.2.0 plugin-registry ... > index.pinned
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

// `image: <repo>:${PALANTARR_TAG:?…}`, the repo maybe a variable's default.
const IMAGE = /^(\s*image:\s*)(\$\{[A-Z_]+:-)?([^\s:}]+)(\})?:\$\{PALANTARR_TAG:\?[^}]*\}\s*$/;
// An .env line naming an image another variable can choose.
const ENV_IMAGE = /^(#\s*)?(PALANTARR_[A-Z_]*IMAGE=)([^\s:@]+)\s*$/;
const ENV_TAG = /^(#\s*)?PALANTARR_TAG=.*$/;

/** `text` with each image as `<repo>@<digest>` (a variable's default
 *  pinned, the variable kept), and `PALANTARR_TAG` the release's, `digest(ref)`
 *  giving the digest of `<repo>:<tag>`. */
export function pin(text, tag, digest) {
  const pinned = (repo) => `${repo}@${digestOf(repo, tag, digest)}`;
  return text
    .split("\n")
    .map((line) => {
      let m = IMAGE.exec(line);
      if (m) return `${m[1]}${m[2] ?? ""}${pinned(m[3])}${m[4] ?? ""}`;
      m = ENV_IMAGE.exec(line);
      if (m) return `${m[1] ?? ""}${m[2]}${pinned(m[3])}`;
      m = ENV_TAG.exec(line);
      if (m) return `${m[1] ?? ""}PALANTARR_TAG=${tag}`;
      return line;
    })
    .join("\n");
}

/** A chart's `values` with its `digests: {}` filled in: each component's
 *  image (`<prefix>/palantarr-<component>`) by name, with the digest its
 *  release tag has. */
export function pinChart(values, prefix, components, tag, digest) {
  const at = /^( *)digests: \{\}$/m.exec(values);
  if (!at) throw new Error("the chart's values have no `digests: {}` to fill in");
  const lines = components.map((c) => {
    const name = `palantarr-${c}`;
    return `${at[1]}  ${name}: ${digestOf(`${prefix}/${name}`, tag, digest)}`;
  });
  return values.replace(at[0], [`${at[1]}digests:`, ...lines].join("\n"));
}

// An index's artifact on main: `image:` or `wasm:` `<repo>:main`.
const INDEX_ARTIFACT = /^(\s+(image|wasm): )(\S+):main\s*$/;
// The version it lists main's build as: what its signature binds.
const INDEX_MAIN = /^(\s+- version: )main\s*$/;
// Its links into the repository on main: raw files, trees and blobs.
const INDEX_LINK = /(?<!- url: )(https:\/\/(?:raw\.githubusercontent\.com\/[^/\s]+\/[^/\s]+|github\.com\/[^/\s]+\/[^/\s]+\/(?:tree|blob))\/)main\//g;

/** The registry `index` (its YAML text) as a release's: each `:main` image
 *  and Wasm component `<repo>@<digest>`, `digest(ref, kind)` giving that of
 *  `<repo>:<tag>` (`kind` `image` or `wasm`), each `main` version the
 *  release's (what its signatures bind), and its links to the repository at
 *  the release's git tag, `v<tag>`. The images of the components in `later`
 *  carry this index, so they're built after it and have no digest yet:
 *  each is `<repo>:<tag>`. */
export function pinIndex(index, tag, digest, later = []) {
  const unbuilt = (repo) => later.some((c) => repo.endsWith(`/palantarr-${c}`));
  let pinned = 0;
  const out = index
    .split("\n")
    .map((line) => {
      const version = INDEX_MAIN.exec(line);
      if (version) return `${version[1]}${tag}`;
      const m = INDEX_ARTIFACT.exec(line);
      if (!m) return line.replace(INDEX_LINK, `$1v${tag}/`);
      if (unbuilt(m[3])) return `${m[1]}${m[3]}:${tag}`;
      pinned++;
      return `${m[1]}${m[3]}@${digestOf(m[3], tag, (ref) => digest(ref, m[2]))}`;
    })
    .join("\n");
  if (!pinned) throw new Error("the index names no `:main` artifact to pin");
  return out;
}

/** The registries `index` names (palantarr's plugin repositories'), each with
 *  the signer it's named with, as YAML lines. */
export function named(index) {
  const block = /^registries:\n((?:(?: .*)?\n)*)/m.exec(index)?.[1] ?? "";
  return block.split(/^(?= {2}- url: )/m).filter((e) => /\S/.test(e)).map((entry) => {
    const m = /^ {2}- url: https:\/\/raw\.githubusercontent\.com\/([^/\s]+\/[^/\s]+)\/main\/registry\/index\.yaml\n {4}signer:\n((?: {6}\S.*\n)+)\s*$/.exec(entry);
    if (!m) throw new Error(`a registry named here is a GitHub repository's on main, and who signs it:\n${entry}`);
    return { repository: m[1], signer: m[2] };
  });
}

/** `index` with what the registries it names released in their place: each
 *  plugin of `released(repository)` (`{ tag, index }`, its newest release's
 *  and that release's index, by digest), held to the signer its registry is
 *  named with, its pictures where its repository has them. */
export async function withReleased(index, released) {
  const registries = named(index);
  let out = index.replace(/^registries:\n(?:(?: .*)?\n)*/m, "");
  const ids = new Set([...out.matchAll(/^ {2}- id: (\S+)$/gm)].map((m) => m[1]));
  for (const { repository, signer } of registries) {
    const { tag, index: theirs } = await released(repository);
    const [, ...entries] = theirs.replace(/^registries:\n(?:(?: .*)?\n)*/m, "").split(/^(?= {2}- id: )/m);
    if (!entries.length) throw new Error(`${repository} ${tag} lists no plugin`);
    for (const entry of entries) {
      const id = /^ {2}- id: (\S+)$/m.exec(entry)[1];
      const said = `${repository} ${tag}'s ${id}`;
      if (ids.has(id)) throw new Error(`${said} is listed already`);
      ids.add(id);
      if (/^ {4}signer:/m.test(entry)) throw new Error(`${said} names a signer of its own`);
      const loose = [...entry.matchAll(/^\s+(?:image|wasm): (\S+)$/gm)].map((m) => m[1]).filter((a) => !/@sha256:[0-9a-f]{64}$/.test(a));
      if (loose.length) throw new Error(`${said} isn't by digest: ${loose.join(", ")}`);
      const at = `https://raw.githubusercontent.com/${repository}/${tag}/registry/`;
      const held = entry.trimEnd().replace(/^ {2}- id: .*$/m, `$&\n    signer:\n${signer.replace(/^ {6}/gm, "      ").trimEnd()}`);
      out = `${out.trimEnd()}\n${held.replace(/^( {4}icon: | {6}- src: )(?!data:|https?:)/gm, `$1${at}`)}\n`;
    }
  }
  return out;
}

/** A repository's newest release: its tag, and the index it published. */
async function newestRelease(repository) {
  const ask = async (url, headers = {}) => {
    const answer = await fetch(url, { headers, signal: AbortSignal.timeout(60_000) });
    if (!answer.ok) throw new Error(`${url}: HTTP ${answer.status}`);
    return answer;
  };
  const token = process.env.GH_TOKEN ? { Authorization: `Bearer ${process.env.GH_TOKEN}` } : {};
  const { tag_name: tag } = await (await ask(`https://api.github.com/repos/${repository}/releases/latest`, token)).json();
  if (!/^v\d+\.\d+\.\d+$/.test(tag)) throw new Error(`${repository}'s newest release is ${tag}: not a vX.Y.Z`);
  return { tag, index: await (await ask(`https://github.com/${repository}/releases/download/${tag}/index.yaml`)).text() };
}

/** `digest(<repo>:<tag>)`, which must be one. */
function digestOf(repo, tag, digest) {
  const ref = `${repo}:${tag}`;
  const d = digest(ref).trim();
  if (!/^sha256:[0-9a-f]{64}$/.test(d)) throw new Error(`no digest for ${ref}: ${JSON.stringify(d)}`);
  return d;
}

/** The registry's digest for `ref`: an image's, or (`kind` `wasm`) an OCI
 *  artifact's, which only oras resolves. */
function registryDigest(ref, kind = "image") {
  if (kind === "wasm") return execFileSync("oras", ["resolve", ref], { encoding: "utf8" });
  return execFileSync("docker", ["buildx", "imagetools", "inspect", ref, "--format", "{{.Manifest.Digest}}"], {
    encoding: "utf8",
  });
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const args = process.argv.slice(2);
  if (args[0] === "--index") {
    const [, file, tag, ...later] = args;
    process.stdout.write(await withReleased(pinIndex(readFileSync(file, "utf8"), tag, registryDigest, later), newestRelease));
  } else if (args[0] === "--chart") {
    const [, file, tag, prefix, ...components] = args;
    process.stdout.write(pinChart(readFileSync(file, "utf8"), prefix, components, tag, registryDigest));
  } else {
    const [file, tag] = args;
    process.stdout.write(pin(readFileSync(file, "utf8"), tag, registryDigest));
  }
}
