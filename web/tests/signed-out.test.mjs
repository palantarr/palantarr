// What a call says once the login's session has ended: the login sends it on
// to its own page, wherever that is.
import { test } from 'node:test';
import assert from 'node:assert/strict';

globalThis.location = new URL('https://palantarr.example/app.html');
globalThis.window = { location: globalThis.location };
globalThis.localStorage = { getItem: () => null, setItem() {}, removeItem() {} };
const { api, pluginImage, triggerDownload } = await import('../lib/api.js');

const SIGNED_OUT = { message: 'Signed out: reload to sign in again' };

/** Every request answered with `res`; what each was sent with. */
function answering(res) {
  const sent = [];
  globalThis.fetch = async (url, opts = {}) => {
    sent.push(opts);
    return typeof res === 'function' ? res() : res;
  };
  return sent;
}

/** What fetch gives for a redirect it was told not to follow. */
const redirect = { type: 'opaqueredirect', ok: false, status: 0, headers: new Headers(), json: async () => { throw new Error('no body'); } };

const CALLS = {
  'a read': () => api.plugins(),
  'a save': () => api.patchSettings({ theme: 'dark' }),
  "a plugin's own call": () => api.pluginApp('shelf', 'POST', 'add', { body: {} }),
  "a plugin's screen": () => api.pluginUi('shelf', 'draw.js'),
  "a plugin's asset": () => api.pluginUiBytes('shelf', 'logo.png'),
  "a plugin's docs": () => api.pluginDoc('shelf', 'README.md'),
  'an image': () => pluginImage('/api/v1/plugins/shelf/images/a'),
  'a download': () => triggerDownload('/api/v1/downloads/shelf/zine/1/file/a'),
};

for (const [what, call] of Object.entries(CALLS)) {
  test(`${what} the login answers for says they're signed out, and isn't sent on to it`, async () => {
    const sent = answering(redirect);
    await assert.rejects(call(), SIGNED_OUT);
    assert.equal(sent.length, 1);
    assert.equal(sent[0].redirect, 'manual', 'what was being saved is never posted to the login');
  });
}

test('a login that refuses rather than redirects is told too; the server\'s own refusal keeps its words', async () => {
  answering(() => new Response('<html>401</html>', { status: 401, headers: { 'content-type': 'text/html' } }));
  await assert.rejects(api.patchSettings({}), SIGNED_OUT);
  answering(() => Response.json({ error: 'sign in to do that' }, { status: 401 }));
  await assert.rejects(api.patchSettings({}), { message: 'sign in to do that', status: 401 });
  answering(() => new Response('<html>502</html>', { status: 502, headers: { 'content-type': 'text/html' } }));
  await assert.rejects(api.patchSettings({}), { message: 'HTTP 502' });
});
