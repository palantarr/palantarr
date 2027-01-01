// Everything a run published can be pulled by anyone, signed out: each
// image and Wasm component by its tag. A package that isn't public is one
// nobody can install, and its push succeeds all the same.
//   node .github/scripts/check-public.mjs ghcr.io/palantarr/images 1.2.0 palantarr-web palantarr-plugin-a-wasm ...
import { pathToFileURL } from "node:url";

const MANIFESTS = ["application/vnd.oci.image.index.v1+json", "application/vnd.oci.image.manifest.v1+json",
  "application/vnd.docker.distribution.manifest.list.v2+json", "application/vnd.docker.distribution.manifest.v2+json"].join(", ");
const AT_ONCE = 8;
const TRIES = 3;

/** Why `<registry>/<path>:<tag>` can't be pulled signed out, or null. */
export async function refusal(images, name, tag, ask = fetch) {
  const [registry, ...path] = images.split("/");
  const repo = [...path, name].join("/");
  const limit = () => ({ signal: AbortSignal.timeout(60_000) });
  const token = await ask(`https://${registry}/token?service=${registry}&scope=repository:${repo}:pull`, limit());
  if (!token.ok) return `${repo}: no one signed out may pull it (HTTP ${token.status}): its package isn't public, or isn't there`;
  const headers = { Authorization: `Bearer ${(await token.json()).token}`, Accept: MANIFESTS };
  const manifest = await ask(`https://${registry}/v2/${repo}/manifests/${tag}`, { ...limit(), method: "HEAD", headers });
  return manifest.ok ? null : `${repo}:${tag}: HTTP ${manifest.status}, signed out`;
}

/** The refusals of all of `names`, each asked again before it counts. */
export async function refusals(images, tag, names, ask = fetch, pause = 5_000) {
  const left = [...names];
  const found = [];
  const one = async (name) => {
    let why = null;
    for (let i = 0; i < TRIES; i++) {
      if (i) await new Promise((r) => setTimeout(r, pause));
      why = await refusal(images, name, tag, ask).catch((e) => `${name}: ${e.message}`);
      if (!why) return;
    }
    found.push(why);
  };
  await Promise.all(Array.from({ length: AT_ONCE }, async () => { while (left.length) await one(left.shift()); }));
  return found.sort();
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [images, tag, ...names] = process.argv.slice(2);
  if (!names.length) { console.error("usage: check-public.mjs <registry/path> <tag> <name>..."); process.exit(2); }
  const wrong = await refusals(images, tag, names);
  for (const why of wrong) console.log(`FAIL ${why}`);
  if (wrong.length) process.exitCode = 1;
  else console.log(`ok   ${names.length} packages, each pulled signed out by ${tag}`);
}
