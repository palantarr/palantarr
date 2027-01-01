// The home page's links into the repository: each page is there, and has the
// heading the link goes to.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';

const REPO = new URL('../../', import.meta.url);
const LINK = /href="https:\/\/github\.com\/palantarr\/palantarr\/blob\/main\/([^"#]+)(?:#([^"]+))?"/g;

/** A heading's anchor, as GitHub makes it. */
const anchor = (heading) => heading.trim().toLowerCase().replace(/[^\p{L}\p{N} _-]/gu, '').replaceAll(' ', '-');

test("the home page's links into the docs go somewhere", () => {
  const links = [...readFileSync(new URL('web/index.html', REPO), 'utf8').matchAll(LINK)];
  assert.ok(links.length > 2, `${links.length} links`);
  for (const [, path, heading] of links) {
    assert.ok(existsSync(new URL(path, REPO)), path);
    if (!heading) continue;
    const anchors = [...readFileSync(new URL(path, REPO), 'utf8').matchAll(/^#+ (.+)$/gm)].map((m) => anchor(m[1]));
    assert.ok(anchors.includes(heading), `${path} has no #${heading}`);
  }
});
