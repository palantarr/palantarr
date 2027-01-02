// A release publishes main's build of its commit: the same content, signed
// for its version, and nothing that main didn't sign.
import { test } from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { promote, promoteAll, versioned } from "../promote.mjs";

const COMMIT = "0123456789abcdef0123456789abcdef01234567";
const BUILT = `sha256:${"a".repeat(64)}`;
const INDEX = JSON.stringify({
  schemaVersion: 2,
  mediaType: "application/vnd.oci.image.index.v1+json",
  manifests: [{ mediaType: "application/vnd.oci.image.manifest.v1+json", digest: `sha256:${"b".repeat(64)}`, size: 9 }],
  annotations: { kept: "yes" },
}, null, 2);

/** A registry and signer that note what they're asked; `refuse(call)` makes
 *  a call fail. */
function tools(refuse = () => false) {
  const calls = [];
  const run = async (program, args, input) => {
    const call = [program, ...args].join(" ");
    calls.push({ call, input });
    if (refuse(call, calls)) throw new Error(`${program} refused`);
    if (args[0] === "resolve") return `${BUILT}\n`;
    if (args[1] === "fetch") return INDEX;
    return "";
  };
  return { calls, run };
}

test("a release's manifest is main's, its version added and nothing else", () => {
  const was = JSON.parse(INDEX);
  const now = JSON.parse(versioned(INDEX, "1.2.0"));
  assert.deepEqual(now.manifests, was.manifests);
  assert.deepEqual(now.annotations, { kept: "yes", "org.opencontainers.image.version": "1.2.0" });
  assert.deepEqual({ ...now, annotations: was.annotations }, was);
  assert.equal(versioned(INDEX, "1.2.0"), versioned(INDEX, "1.2.0"), "a run again publishes the same digest");
});

test("main's build of the commit is verified, then published signed, the tag last", async () => {
  const { calls, run } = tools();
  const digest = await promote("r.example/o/app", COMMIT, "1.2.0", run);
  const pushed = calls.find((c) => c.call.includes("manifest push"));
  assert.equal(digest, `sha256:${createHash("sha256").update(pushed.input).digest("hex")}`);
  assert.notEqual(digest, BUILT, "a digest of its own, with no signature of main's to be read first");
  assert.deepEqual(calls.map((c) => c.call), [
    "oras resolve r.example/o/app:sha-0123456",
    "cosign verify --certificate-oidc-issuer https://token.actions.githubusercontent.com" +
      " --certificate-identity https://github.com/palantarr/palantarr/.github/workflows/images.yml@refs/heads/main" +
      ` -a org.opencontainers.image.version=main-${COMMIT} r.example/o/app@${BUILT}`,
    `oras manifest fetch r.example/o/app@${BUILT}`,
    `oras manifest push --media-type application/vnd.oci.image.index.v1+json r.example/o/app@${digest} -`,
    `cosign sign --yes -a org.opencontainers.image.version=1.2.0 r.example/o/app@${digest}`,
    `oras tag r.example/o/app@${digest} 1.2.0`,
  ]);
});

test("what main didn't sign for the commit is never pushed or signed", async () => {
  const { calls, run } = tools((call) => call.startsWith("cosign verify"));
  const failed = await promoteAll("r.example/o", COMMIT, "1.2.0", ["app"], run, { pause: 0, say: () => {} });
  assert.deepEqual(failed, ["app: cosign refused"]);
  assert.equal(calls.some((c) => /manifest push|cosign sign|oras tag/.test(c.call)), false);
});

test("one that isn't signed isn't tagged, and one that fails once is tried again", async () => {
  const unsigned = tools((call) => call.startsWith("cosign sign"));
  await assert.rejects(promote("r.example/o/app", COMMIT, "1.2.0", unsigned.run), /cosign refused/);
  assert.equal(unsigned.calls.some((c) => c.call.startsWith("oras tag")), false);

  const once = tools((call, calls) => call.startsWith("oras resolve") && calls.length === 1);
  assert.deepEqual(await promoteAll("r.example/o", COMMIT, "1.2.0", ["app", "web"], once.run, { pause: 0, say: () => {} }), []);
  assert.equal(once.calls.filter((c) => c.call.startsWith("oras tag")).length, 2);
});
