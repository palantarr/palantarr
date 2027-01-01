// The emulator's screen (ui/emulator.js), and a game launched in it.
import { expect, openViewer } from '@palantarr/e2e';

import { blankGameBoy } from './games.mjs';

export const PLUGIN = 'emulatorjs-integration';
/** Where a game's file is had from. */
export const GAME_FILE = '**/api/v1/asset-grants/**';

/** Approves the emulator's cores, which the server fetches as a game first
 *  needs one. */
export async function approveCores(page) {
  const approved = await page.request.put(`/api/v1/broker/grants/${PLUGIN}/fetches.cores`, { data: { approved: true } });
  expect(approved.status(), await approved.text()).toBeLessThan(300);
}

/** Its parts, in a viewer's `frame`. */
export const parts = (frame) => ({
  canvas: frame.locator('#ejs-player canvas').first(),
  /** What's said in place of a game that didn't start, or over one whose
   *  start moves nowhere: each with a Retry. */
  said: frame.locator('.emulator-notice, .emulator-waiting, .notice').filter({ visible: true }),
  retry: frame.getByRole('button', { name: 'Retry' }),
  disks: frame.getByRole('button', { name: 'Disks' }),
  /** A disc in its Disks menu, by its file's name without its ending. */
  disk: (name) => frame.getByRole('button', { name, exact: true }),
});

/** Puts `files`, `{ name: bytes }`, in place of every game's own: no test
 *  needs a game in the stack's library, or plays one of anyone's. */
async function hold(page, files) {
  const headers = { 'access-control-allow-origin': '*' };
  const names = Object.keys(files);
  const assets = names.map((filename) => ({ id: filename, filename, size_bytes: files[filename].length, content_type: 'application/octet-stream' }));
  await page.route(/\/api\/v1\/downloads\/.*\/assets$/, (route) => route.fulfill({ json: { assets } }));
  await page.route(/\/api\/v1\/downloads\/.*\/grant\//, (route) => {
    const id = decodeURIComponent(new URL(route.request().url()).pathname.split('/grant/')[1]);
    return route.fulfill({ json: { url: `/api/v1/asset-grants/${names.indexOf(id)}`, expires_in: 600 } });
  });
  await page.route(GAME_FILE, (route) => {
    const n = Number(new URL(route.request().url()).pathname.split('/').pop().split('.')[0]);
    return route.fulfill({ headers, body: files[names[n]] });
  });
}

/** Launches a made-up game of `platform`, kept as `files` (`{ name: bytes }`,
 *  the first opening it), those in `discs` being its other discs. `fault`
 *  is put on the page first, over what's held. */
export async function launch(page, { platform = 'gb', files = { 'Blank.gb': blankGameBoy() }, discs = [], fault = async () => {} } = {}) {
  await hold(page, files);
  await fault(page);
  const item = {
    plugin: 'palantarr-games', media_type: 'game', id: 'made-up', title: 'Made up', available: true, asset_types: [`platform:${platform}`],
    files: Object.keys(files).map((name) => ({ name, kind: discs.includes(name) ? 'disc' : 'data' })),
  };
  const { overlay, frame } = await openViewer(page, item, 'Launch');
  return { overlay, frame, ...parts(frame) };
}
