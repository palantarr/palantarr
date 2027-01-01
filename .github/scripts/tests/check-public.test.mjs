// What's published is for anyone: a package only its owner can pull fails the run.
import { test } from "node:test";
import assert from "node:assert/strict";
import { refusals } from "../check-public.mjs";

const registry = (packages) => async (url, { headers } = {}) => {
  const repo = /repository:([^:]+):pull/.exec(url)?.[1] ?? /\/v2\/(.+)\/manifests\//.exec(url)[1];
  const has = packages[repo];
  if (url.includes("/token?")) return { ok: !!has?.public, status: has?.public ? 200 : 403, json: async () => ({ token: "t" }) };
  assert.equal(headers.Authorization, "Bearer t");
  const ok = has.tags.includes(url.split("/").pop());
  return { ok, status: ok ? 200 : 404 };
};

test("a private package, a missing one and a missing tag are each named", async () => {
  const ask = registry({
    "o/images/palantarr-web": { public: true, tags: ["1.2.0"] },
    "o/images/palantarr-plugin-a-wasm": { public: false, tags: ["1.2.0"] },
    "o/images/palantarr-plugin-b": { public: true, tags: ["main"] },
  });
  const names = ["palantarr-web", "palantarr-plugin-a-wasm", "palantarr-plugin-b", "palantarr-plugin-c"];
  const wrong = await refusals("ghcr.io/o/images", "1.2.0", names, ask, 0);
  assert.equal(wrong.length, 3, wrong.join("\n"));
  assert.match(wrong[0], /plugin-a-wasm: no one signed out may pull it \(HTTP 403\)/);
  assert.match(wrong[1], /plugin-b:1\.2\.0: HTTP 404/);
  assert.match(wrong[2], /plugin-c: no one signed out/);
});

test("one that answers when asked again is fine", async () => {
  let asked = 0;
  const ask = registry({ "o/images/palantarr-web": { public: true, tags: ["main"] } });
  const flaky = async (...a) => { if (!asked++) throw new Error("reset"); return ask(...a); };
  assert.deepEqual(await refusals("ghcr.io/o/images", "main", ["palantarr-web"], flaky, 0), []);
});
