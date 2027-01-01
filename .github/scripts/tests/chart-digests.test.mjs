// A release's chart holds each of its images to the commit's digest.
import { test } from "node:test";
import assert from "node:assert/strict";
import { digestProblems, parseDigests, releaseImages } from "../chart-digests.mjs";

const d = (c) => `sha256:${c.repeat(64)}`;
const rendered = `apiVersion: apps/v1
kind: Deployment
spec:
  template:
    spec:
      containers:
        - name: server
          image: "ghcr.io/o/palantarr-server:1.2.0@${d("a")}"
        - name: web
          image: ghcr.io/o/palantarr-web:1.2.0@${d("b")}
        - name: proxy
          image: quay.io/oauth2-proxy/oauth2-proxy:v7.7.1@${d("c")}
---
        - name: again
          image: "ghcr.io/o/palantarr-server:1.2.0@${d("a")}"
`;
const commit = parseDigests(`palantarr-server ${d("a")}\npalantarr-web ${d("b")}\n`);

test("the release's images are its own, by name; others' are left alone", () => {
  assert.deepEqual(
    releaseImages(rendered).map((i) => i.name),
    ["palantarr-server", "palantarr-web", "palantarr-server"],
  );
});

test("a chart holding every image to the commit's digest passes", () => {
  assert.deepEqual(digestProblems(rendered, commit), []);
});

test("a chart with one digest swapped fails, naming it", () => {
  const swapped = rendered.replace(`palantarr-web:1.2.0@${d("b")}`, `palantarr-web:1.2.0@${d("e")}`);
  const problems = digestProblems(swapped, commit);
  assert.equal(problems.length, 1);
  assert.match(problems[0], /palantarr-web.*pinned to sha256:e{64}.*is sha256:b{64}/);
});

test("an image the commit has no digest for fails", () => {
  const problems = digestProblems(rendered, parseDigests(`palantarr-server ${d("a")}\n`));
  assert.deepEqual(problems, [`ghcr.io/o/palantarr-web:1.2.0: no digest for the commit's palantarr-web`]);
});

test("a chart pinning none of the release's images fails", () => {
  assert.equal(digestProblems("image: ghcr.io/o/palantarr-web:1.2.0\n", commit).length, 1);
});
