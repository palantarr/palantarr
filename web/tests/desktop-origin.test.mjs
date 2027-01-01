// In the desktop app the page is the app's own files, not on the server's
// origin: what a viewer streams resolves against the server, and the app's
// one policy lets a viewer frame do what the web's frame policy lets it.
// Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const SERVER = 'http://127.0.0.1:8090';
globalThis.location = new URL('tauri://localhost/index.html');
globalThis.window = {
  location: globalThis.location,
  __PALANTARR_ENV__: { localServerUrl: SERVER, instanceUrl: SERVER },
  addEventListener() {},
  dispatchEvent() {},
};
globalThis.localStorage = { getItem: () => null, setItem() {}, removeItem() {} };
globalThis.sessionStorage = { getItem: () => null, setItem() {}, removeItem() {} };
globalThis.fetch = async () =>
  new Response(JSON.stringify({ url: '/api/v1/asset-grants/tok', expires_in: 60 }), {
    status: 200,
    headers: { 'content-type': 'application/json' },
  });
const { createHost } = await import('../lib/host.js');
const { apiOrigin } = await import('../lib/api.js');
const { framePolicy } = await import('../lib/frame-policy.js');

test('the API is at the server, not the page', () => {
  assert.equal(apiOrigin(), SERVER);
});

test('a grant URL resolves against the server, not the page', async () => {
  const host = createHost({ plugin: 'player', context: { plugin: 'films', media_type: 'movie', item_id: '1' } });
  const grant = await host.assetGrantUrl('a1');
  assert.equal(grant.url, `${SERVER}/api/v1/asset-grants/tok`);
});

/** `policy`'s directives, each a set of its sources. */
function directives(policy) {
  return new Map(
    policy.split(';').map((d) => d.trim()).filter(Boolean).map((d) => {
      const [name, ...sources] = d.split(/\s+/);
      return [name, new Set(sources)];
    }),
  );
}

/** Whether `sources` allow `source`: itself, or for a network origin `*`
 *  or its scheme (`http:`). */
function allows(sources, source) {
  const scheme = /^(https?:)\/\//.exec(source)?.[1];
  return sources.has(source) || (scheme !== undefined && (sources.has('*') || sources.has(scheme)));
}

test("the desktop policy is no narrower than a viewer frame's", () => {
  const tauri = JSON.parse(readFileSync(new URL('../../desktop/tauri.conf.json', import.meta.url), 'utf8'));
  const app = directives(tauri.app.security.csp);
  const frame = directives(framePolicy([], { mediaOrigin: SERVER }));
  for (const [name, sources] of frame) {
    if (name === 'default-src') continue;
    const granted = app.get(name) ?? app.get('default-src') ?? new Set();
    for (const s of sources) assert.ok(allows(granted, s), `${name} lacks ${s}: ${tauri.app.security.csp}`);
  }
});
