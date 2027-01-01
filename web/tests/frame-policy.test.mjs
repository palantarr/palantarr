// A framed plugin screen's content security policy: run with
// `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { framePolicy } from '../lib/frame-policy.js';

const directive = (policy, name) => policy.split(';').map((d) => d.trim()).find((d) => d.startsWith(`${name} `)) || '';

// Its own requests go without the login cookie (its origin is opaque, so
// they're cross-site): its images come through the host, as blob: URLs.
test('a frame shows images only as data or through the host, so it can send nothing out by an image URL', () => {
  const policy = framePolicy([]);
  assert.equal(directive(policy, 'img-src'), 'img-src data: blob:');
  assert.ok(policy.includes("default-src 'none'"));
  assert.equal(directive(policy, 'connect-src'), '');
});

test("a signed plugin's declared origins may be fetched from, and only valid https origins", () => {
  const policy = framePolicy(['https://models.example', 'http://plain.example', 'https://x/;']);
  assert.equal(directive(policy, 'connect-src'), 'connect-src https://models.example');
});

test('a frame runs only the module it was sent, from a blob: URL: no inline script', () => {
  assert.equal(directive(framePolicy([]), 'script-src'), 'script-src blob:');
});
