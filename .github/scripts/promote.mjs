// Publishes what main built, tested and signed as a release, rebuilding
// nothing: each image and Wasm component of a commit, by its version's tag.
//   node .github/scripts/promote.mjs ghcr.io/palantarr/images <commit> 1.2.0 palantarr-web ...
//
// Each is main's own manifest with the version added to its annotations, so
// what runs is byte for byte main's, under a digest of the release's own. It
// needs one: a signature binds the version installed, and a server reads the
// first signature a digest has, which on main's digest says `main-<commit>`.
import { execFile } from "node:child_process";
import { createHash } from "node:crypto";
import { pathToFileURL } from "node:url";

const VERSION = "org.opencontainers.image.version";
const ISSUER = "https://token.actions.githubusercontent.com";
const SIGNER = "https://github.com/palantarr/palantarr/.github/workflows/images.yml@refs/heads/main";
const AT_ONCE = 8;
const TRIES = 3;

/** `manifest` (its JSON) as `version`'s: the annotation added, nothing else
 *  changed. The same each time, so a release run again publishes the same. */
export function versioned(manifest, version) {
  const read = JSON.parse(manifest);
  return JSON.stringify({ ...read, annotations: { ...read.annotations, [VERSION]: version } });
}

const digestOf = (text) => `sha256:${createHash("sha256").update(text).digest("hex")}`;

/** Publishes `repo`'s artifact of `commit` as `version`, `run(program, args,
 *  input)` giving what a program prints; its digest. Main's must be signed by
 *  main's own build of that commit. The tag comes last: it never names
 *  something unsigned. */
export async function promote(repo, commit, version, run) {
  const built = (await run("oras", ["resolve", `${repo}:sha-${commit.slice(0, 7)}`])).trim();
  if (!/^sha256:[0-9a-f]{64}$/.test(built)) throw new Error(`${repo}: no digest for main's build: ${JSON.stringify(built)}`);
  await run("cosign", ["verify", "--certificate-oidc-issuer", ISSUER, "--certificate-identity", SIGNER,
    "-a", `${VERSION}=main-${commit}`, `${repo}@${built}`]);
  const manifest = versioned(await run("oras", ["manifest", "fetch", `${repo}@${built}`]), version);
  const digest = digestOf(manifest);
  const type = JSON.parse(manifest).mediaType;
  if (!type) throw new Error(`${repo}@${built}: its manifest says no mediaType`);
  await run("oras", ["manifest", "push", "--media-type", type, `${repo}@${digest}`, "-"], manifest);
  await run("cosign", ["sign", "--yes", "-a", `${VERSION}=${version}`, `${repo}@${digest}`]);
  await run("oras", ["tag", `${repo}@${digest}`, version]);
  return digest;
}

/** What `program` prints, given `input`; what it said when it fails. */
function output(program, args, input) {
  return new Promise((done, failed) => {
    const child = execFile(program, args, { maxBuffer: 64 << 20 }, (error, stdout, stderr) =>
      error ? failed(new Error(`${program} ${args[0]}: ${stderr.trim() || error.message}`)) : done(stdout));
    child.stdin.end(input ?? "");
  });
}

/** Promotes each of `names`, several at once, each tried again before it
 *  counts as failed; why each that failed did. */
export async function promoteAll(images, commit, version, names, run = output, { pause = 5_000, say = console.log } = {}) {
  const left = [...names];
  const failed = [];
  const one = async (name) => {
    for (let n = 1; ; n++) {
      try {
        const digest = await promote(`${images}/${name}`, commit, version, run);
        say(`ok   ${name}:${version} ${digest}`);
        return;
      } catch (e) {
        if (n === TRIES) return void failed.push(`${name}: ${e.message}`);
        say(`${name}: ${e.message}: trying again`);
        await new Promise((r) => setTimeout(r, pause));
      }
    }
  };
  await Promise.all(Array.from({ length: AT_ONCE }, async () => { while (left.length) await one(left.shift()); }));
  return failed.sort();
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [images, commit, version, ...names] = process.argv.slice(2);
  if (!/^[0-9a-f]{40}$/.test(commit ?? "") || !version || !names.length) {
    console.error("usage: promote.mjs <registry/path> <commit> <version> <name>...");
    process.exit(2);
  }
  const failed = await promoteAll(images, commit, version, names);
  for (const why of failed) console.error(`FAIL ${why}`);
  if (failed.length) process.exitCode = 1;
}
