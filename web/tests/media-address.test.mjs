// Large media by an address of its own, on the page's side: it's tried
// before anything is opened from it, and one out of reach is said or the
// app's used, as the server's rule has it.
import { beforeEach, test } from 'node:test';
import assert from 'node:assert/strict';

globalThis.location = new URL('https://palantarr.example/app.html');
globalThis.window = { location: globalThis.location, addEventListener() {}, dispatchEvent() {} };
globalThis.localStorage = { getItem: () => null, setItem() {}, removeItem() {} };
globalThis.sessionStorage = { getItem: () => null, setItem() {}, removeItem() {} };
const { downloadFrom, forgetMediaAddress, usable } = await import('../lib/media-address.js');
const { api, downloadBundleUrl, downloadFileUrl, triggerDownload } = await import('../lib/api.js');
const { sessionHost } = await import('../lib/sessions.js');
const { framePolicy, sessionPolicy } = await import('../lib/frame-policy.js');

const MEDIA = 'https://media.example.com:8443';
const GRANT = '/api/v1/asset-grants/t';

let asked = [];
/** A server whose media address is `address`, reached or not (`reached`, a
 *  status or an error), its rule out of reach `out`. */
function serving({ address = MEDIA, reached = 204, out = 'say' } = {}) {
  asked = [];
  globalThis.fetch = async (url, opts = {}) => {
    const at = new URL(url, location.href);
    asked.push({ url: at.href, method: opts.method || 'GET', opts });
    const on = at.searchParams.get('by') === 'app' && out === 'app' ? '' : address || '';
    if (at.pathname === '/api/v1/media-address') return Response.json({ address, out_of_reach: out });
    if (at.pathname === '/api/v1/asset-grants/-') {
      if (reached instanceof Error) throw reached;
      return new Response(reached === 204 ? null : 'x', { status: reached });
    }
    if (at.pathname.endsWith('/sessions')) {
      const n = asked.filter((a) => a.url.includes('/sessions') && a.method === 'POST').length;
      return Response.json({ state: 'started', id: `s${n}`, url: `${on.replace('http', 'ws')}/api/v1/session-grants/t${n}` });
    }
    if (at.pathname.includes('/sessions/')) return new Response(null, { status: 204 });
    return Response.json({ url: on + GRANT, expires_in: 300 });
  };
}
const AWAY = new TypeError('Failed to fetch');
const urls = () => asked.map((a) => a.url.replace(location.origin, ''));
const SAID = /https:\/\/media\.example\.com:8443, which can't be reached.*certificate/;

beforeEach(forgetMediaAddress);

test('with no media address nothing is tried, and a download is the app\'s', async () => {
  serving({ address: null });
  const got = await usable({ url: GRANT, expires_in: 300 }, assert.fail);
  assert.deepEqual(got, { url: `https://palantarr.example${GRANT}`, expires_in: 300 });
  const file = downloadFileUrl('vault', 'film', '1', 'a');
  assert.equal(await downloadFrom(file), file);
  assert.deepEqual(urls(), ['/api/v1/media-address']);
});

test('the address is tried once, without the login, and then used', async () => {
  serving();
  for (let n = 0; n < 3; n++) assert.equal((await usable({ url: MEDIA + GRANT }, assert.fail)).url, MEDIA + GRANT);
  assert.deepEqual(urls(), [`${MEDIA}/api/v1/asset-grants/-`]);
  assert.equal(asked[0].opts.credentials, 'omit');
});

test('one that fails at first is tried once more, as the app around the page may have to be asked of it', async () => {
  serving();
  const answers = globalThis.fetch;
  let failed = 0;
  globalThis.fetch = async (url, opts) => {
    if (url.endsWith('/asset-grants/-') && !failed++) { asked.push({ url }); throw AWAY; }
    return answers(url, opts);
  };
  assert.equal((await usable({ url: MEDIA + GRANT }, assert.fail)).url, MEDIA + GRANT);
  assert.equal(asked.length, 2);

  forgetMediaAddress();
  serving({ reached: AWAY });
  await assert.rejects(usable({ url: MEDIA + GRANT }, assert.fail), SAID);
  assert.equal(asked.length, 3, 'twice, and the rule read: no more');

  forgetMediaAddress();
  serving({ reached: new DOMException('late', 'TimeoutError') });
  await assert.rejects(usable({ url: MEDIA + GRANT }, assert.fail), SAID);
  assert.equal(asked.length, 2, 'one that never answered is not waited for twice');
});

test('one out of reach is said, and tried again when asked again', async () => {
  for (const reached of [AWAY, 502]) {
    forgetMediaAddress();
    serving({ reached });
    await assert.rejects(usable({ url: MEDIA + GRANT }, assert.fail), reached === AWAY ? SAID : /Something else answers there \(HTTP 502\)/);
    serving();
    assert.equal((await usable({ url: MEDIA + GRANT }, assert.fail)).url, MEDIA + GRANT, 'back, and not held against it');
  }
});

test("a session falls back to the app's address only if the rule lets it", async () => {
  serving({ reached: AWAY, out: 'app' });
  const host = sessionHost({}, { plugin: 'deck', id: 'play' }, {}, new EventTarget());
  const started = await host.startSession();
  assert.deepEqual([started.id, started.url], ['s2', 'wss://palantarr.example/api/v1/session-grants/t2']);
  const ended = asked.findIndex((a) => a.method === 'DELETE' && a.url.endsWith('/sessions/s1'));
  const again = asked.findIndex((a) => a.url.endsWith('/sessions?by=app'));
  assert.ok(ended > 0 && ended < again, 'the first ends before the next starts: a plugin may run one');

  forgetMediaAddress();
  serving({ reached: AWAY });
  await assert.rejects(host.startSession(), SAID);
  assert.ok(asked.some((a) => a.method === 'DELETE'), 'and the one that can\'t be seen is ended');
});

test('a download is fetched from the media address by its grant, with nothing of the user\'s', async () => {
  const [file, zip] = [downloadFileUrl('vault', 'film', '1', 'a'), downloadBundleUrl('vault', 'film', '1', ['subtitle'])];
  serving();
  assert.equal(await downloadFrom(file), MEDIA + GRANT);
  assert.equal(await downloadFrom(zip), MEDIA + GRANT);
  assert.ok(urls().includes(`${file}?by=grant`) && urls().includes(`${zip}&by=grant`), urls().join('\n'));
  serving();
  globalThis.fetch = async (url, opts) => { asked.push({ url, opts }); return new Response('no', { status: 404 }); };
  await assert.rejects(triggerDownload(MEDIA + GRANT), /HTTP 404/);
  assert.deepEqual([asked[0].opts.headers, asked[0].opts.credentials], [{}, 'omit']);

  forgetMediaAddress();
  serving({ reached: AWAY });
  await assert.rejects(downloadFrom(file), SAID);
  serving({ reached: AWAY, out: 'app' });
  forgetMediaAddress();
  assert.equal(await downloadFrom(zip), `https://palantarr.example${zip}&by=app`);
});

test('a viewer\'s frame may reach the media address and no other', () => {
  const app = { mediaOrigin: 'https://palantarr.example' };
  const policy = framePolicy([], { ...app, mediaAddress: MEDIA });
  assert.match(policy, /media-src blob: https:\/\/palantarr\.example https:\/\/media\.example\.com:8443;/);
  assert.match(policy, /connect-src blob: data: https:\/\/palantarr\.example https:\/\/media\.example\.com:8443$/);
  assert.match(sessionPolicy('wss://palantarr.example', { mediaAddress: MEDIA }), /connect-src wss:\/\/palantarr\.example wss:\/\/media\.example\.com:8443$/);
  assert.doesNotMatch(framePolicy([], { mediaAddress: MEDIA }), /media/, 'a screen that is no viewer reaches nothing');
  for (const bad of ['https://a.example *', 'https://a.example; img-src *', 'ftp://a.example']) {
    assert.throws(() => framePolicy([], { ...app, mediaAddress: bad }), /not an address/, bad);
  }
});
