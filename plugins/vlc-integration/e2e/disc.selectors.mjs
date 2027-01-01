// What VLC integration is checked by: the test disc wherever the stack's library holds it, and the app's player in its frame.
import { test, connected as pictured, needsPlugin, openViewer, running, sessionPlayer, titleWithFile } from '@palantarr/e2e';

export const PLUGIN = 'vlc-integration';
export const SESSIONS = `/api/v1/viewers/${PLUGIN}/disc/sessions`;
/** The organisation's test disc (big-buck-bunny-bluray): a film, a menu, a popup menu and a page that says back keys. */
const DISC = /big.buck.bunny[^/]*\.iso$/i;
/** How long a disc may take to its first picture: Java starts with it. */
const STARTS = 30_000;

/** The test disc's title, or the test skipped where the stack hasn't both it and the plugin. */
export async function disc(page) {
  await needsPlugin(page, PLUGIN);
  const row = await titleWithFile(page, DISC);
  test.skip(!row, 'the library has no test disc');
  return row;
}

/** Has the discs `page` opens start at their menu, wherever one was left, and leaves that as it is. */
export const fromTheStart = (page) => page.route('**/api/v1/progress/**', (route) => route.fulfill({
  json: route.request().method() === 'GET' ? { items: [], failures: [] } : { updated: [], failures: [] },
}));

/** `row` played: its overlay, frame, player, stage and picture. */
export async function open(page, row) {
  const { overlay, frame } = await openViewer(page, row, 'Play');
  return { overlay, frame, ...sessionPlayer(frame) };
}

/** Waits until the disc in `frame` runs, its picture as large as a disc's. */
export async function connected(frame) {
  await running(frame, STARTS);
  await pictured(sessionPlayer(frame).player, '1920×1080');
}
