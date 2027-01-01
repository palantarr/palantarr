// A release's charts, rendered, hold each of its own images to the digest
// the commit's image has: the one `verify` runs (`sha-<commit>`).
//   node .github/scripts/chart-digests.mjs names < rendered.yaml
//   node .github/scripts/chart-digests.mjs check digests.txt < rendered.yaml
// `names` lists the release's images (`palantarr-<component>`); `check`
// compares them with `digests.txt`'s `<name> <digest>` lines.
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

// `image: <repo>[:<tag>]@sha256:<hex>`, quoted or not.
const PINNED = /^\s*image:\s*"?([^\s"@]+)@(sha256:[0-9a-f]{64})"?\s*$/;

/** Each image the rendered `text` pins that is the release's own (its
 *  name, the repository's last part, `palantarr-…`), with its digest. */
export function releaseImages(text) {
  const images = [];
  for (const line of text.split("\n")) {
    const m = PINNED.exec(line);
    if (!m) continue;
    const name = m[1].split("/").pop().replace(/:[^:]*$/, "");
    if (name.startsWith("palantarr-")) images.push({ ref: m[1], name, digest: m[2] });
  }
  return images;
}

/** Why the rendered `text` doesn't hold its images to `digests` (name to
 *  the digest the commit's image has): one line each, none when it does. */
export function digestProblems(text, digests) {
  const images = releaseImages(text);
  if (!images.length) return ["no image of the release's is pinned by digest"];
  const problems = new Set();
  for (const { ref, name, digest } of images) {
    const want = digests.get(name);
    if (!want) problems.add(`${ref}: no digest for the commit's ${name}`);
    else if (want !== digest) problems.add(`${ref}: pinned to ${digest}, the commit's ${name} is ${want}`);
  }
  return [...problems];
}

/** `<name> <digest>` lines as a map. */
export function parseDigests(text) {
  return new Map(
    text
      .split("\n")
      .map((l) => l.trim().split(/\s+/))
      .filter((p) => p.length === 2),
  );
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [cmd, file] = process.argv.slice(2);
  const rendered = readFileSync(0, "utf8");
  if (cmd === "names") {
    process.stdout.write([...new Set(releaseImages(rendered).map((i) => i.name))].map((n) => `${n}\n`).join(""));
  } else if (cmd === "check") {
    const problems = digestProblems(rendered, parseDigests(readFileSync(file, "utf8")));
    for (const p of problems) console.log(`FAIL ${p}`);
    process.exitCode = problems.length ? 1 : 0;
  } else {
    console.error("usage: chart-digests.mjs names | check <digests>");
    process.exitCode = 2;
  }
}
