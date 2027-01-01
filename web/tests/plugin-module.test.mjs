// A plugin's modules run only as the shell imports them: the server sends a
// plugin's scripts as text/plain (so none runs from its URL, whatever a page
// injects), and the shell imports their text by a blob: URL, in one place.
// Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';

globalThis.location = new URL('http://palantarr.localhost/');
globalThis.window = { location: globalThis.location, addEventListener() {}, dispatchEvent() {} };
globalThis.localStorage = { getItem: () => null, setItem() {}, removeItem() {} };
globalThis.sessionStorage = { getItem: () => null, setItem() {}, removeItem() {} };
const { createHost } = await import('../lib/host.js');

/** A server answering every UI file as `type`. */
function serving(type, body = 'export const a = 1;') {
  globalThis.fetch = async () => new Response(body, { status: 200, headers: { 'content-type': type } });
}

test("a module's text comes as the server sends it, text/plain", async () => {
  serving('text/plain; charset=utf-8');
  assert.equal(await createHost({ plugin: 'shelf' }).moduleSource('draw.js'), 'export const a = 1;');
});

test('a login page in its place is a sign-out, not a module', async () => {
  serving('text/html', '<html>');
  await assert.rejects(createHost({ plugin: 'shelf' }).moduleSource('draw.js'), /Signed out/);
  serving('application/octet-stream');
  await assert.rejects(createHost({ plugin: 'shelf' }).moduleSource('draw.js'), /not a module/);
});

test("the shell imports a plugin's code in one place: host.js's importModule", () => {
  const lib = new URL('../lib/', import.meta.url);
  const importing = [new URL('../app.js', import.meta.url), ...readdirSync(lib).filter((f) => f.endsWith('.js')).map((f) => new URL(f, lib))]
    // One of the shell's own files, named in place, isn't a plugin's.
    .filter((u) => /\bimport\((?!'\.\.?\/)/.test(readFileSync(u, 'utf8')))
    .map((u) => u.pathname.split('/').pop());
  assert.deepEqual(importing, ['host.js']);
});
