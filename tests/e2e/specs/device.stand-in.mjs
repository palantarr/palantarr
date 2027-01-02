// A stand-in for the app around the web app: what its window tells its own
// pages (`__PALANTARR_SHELL__`) and the device's endpoint they ask
// (desktop/src/device.rs), so setup runs in a browser. The real one is
// tests/e2e/app's.

/** Where its old data goes: long, with nowhere of its own to break, as a
 *  phone's is. */
export const SET_ASIDE = '/data/user/0/com.example.media.desktop/palantarr/old-data-1';

/** Makes `page` the app's, on a device not set up, its home on the stack at
 *  `origin`. The one server it can find is that stack; signing in there is
 *  waited for as many times as `waits` says. What it's asked to be, in
 *  `chosen`. With `refused`, it's the server already, and another version's
 *  data keeps that from starting, as `refused` says: trying again doesn't
 *  help, beginning again does (`start` and `begin-again` in `chosen`).
 *  `ownPage()`: whether that server signs people in on its
 *  own page alone.
 *  `shows()`: the certificate the server shows, which the device doesn't
 *  trust; AUTHORITY signs it. */
/** What any file given holds: the authority of a server that `shows` one. */
export const AUTHORITY = { name: 'Example Home Authority', issuer: 'Example Home Authority', expires: '2035-01-01T00:00:00Z', sha256: 'a1'.repeat(32), pem: 'the authority' };

export async function standInDevice(page, origin, { waits = 1, refused = null, shows = null, ownPage = null } = {}) {
  const chosen = [];
  let device = { mode: null, server: null, keep_copy: false, profile: null, local: null, login: null };
  if (refused) Object.assign(device, { mode: 'server', problem: refused, begins_again: true });
  let waiting = 0;
  const signingIn = (server) => (ownPage?.() ? { server, step: 'not_offered' } : waiting > 0
    ? { server, step: 'waiting', code: 'WDJB-MJHT', page: `${origin}/dex/device`, link: `${origin}/dex/device?user_code=WDJB-MJHT` }
    : { server, step: 'signed_in' });
  const asked = {
    'GET ': () => {
      if (device.login) { waiting -= 1; device.login = signingIn(device.login.server); }
      return device;
    },
    'PUT ': async (choice) => {
      chosen.push(choice);
      // The server's own page, opened next, isn't the app's home.
      if (!choice.keep_copy) await page.addInitScript(() => { window.__PALANTARR_SHELL__ = { home: 'https://tauri.localhost/app.html' }; });
      // A copy's own server is the stack too: as good as in step with it.
      device = { ...device, keep_copy: false, profile: null, ...choice, local: choice.keep_copy ? origin : null };
      return device;
    },
    'POST /probe': ({ server, trust = {} }) => {
      const shown = server === origin.replace(/^http:/, shows ? 'https:' : 'http:') && shows?.();
      const taken = shown && (trust.unchecked || trust.authority === AUTHORITY.pem || trust.certificates?.[shown.host] === shown.sha256);
      if (shown && !taken) return { answer: 'certificate', shown };
      return { answer: taken || (!shows && server === origin) ? 'login' : 'nothing' };
    },
    'POST /authority': ({ file }) => (atob(file).includes('BEGIN') ? AUTHORITY : null),
    'POST /start': () => { chosen.push('start'); return device; },
    'POST /begin-again': () => {
      chosen.push('begin-again');
      device = { ...device, local: origin, problem: null, begins_again: false };
      return { ...device, set_aside: SET_ASIDE };
    },
    'POST /login': ({ server }) => {
      waiting = waits;
      device.login = signingIn(server);
      return device;
    },
  };
  await page.route('**/stand-in/v1/device{,/*}', async (route) => {
    const request = route.request();
    const path = new URL(request.url()).pathname.replace(/^\/stand-in\/v1\/device/, '');
    const said = await asked[`${request.method()} ${path}`](request.postDataJSON());
    if (!said) return route.fulfill({ status: 400, json: { error: "there's no certificate in that" } });
    return route.fulfill({ json: { offers: ['server', 'client', 'keep_copy'], suggests: { keep_copy: true }, problem: null, ...said } });
  });
  await page.addInitScript((home) => {
    window.__PALANTARR_SHELL__ = { home: `${home}/app.html`, device: { url: `${home}/stand-in`, token: 'stand-in' } };
  }, origin);
  return { chosen };
}
