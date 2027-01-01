// What Dolphin integration is checked by: a free GameCube game wherever the stack's library holds it, and the app's player in its frame.
import { test, connected as pictured, needsPlugin, openViewer, running, sessionPlayer, titleWithFile } from '@palantarr/e2e';

export const PLUGIN = 'dolphin-integration';
export const SESSIONS = `/api/v1/viewers/${PLUGIN}/gamecube/sessions`;
/** A free game of the dev stack's media (deploy/dev/media.json): blocks to move, by the pad. */
const GAME = /blockdude[^/]*\.dol$/i;
/** How long a game may take to its first picture: Dolphin is fetched for the first. */
const STARTS = 90_000;

/** The free game's title, or the test skipped where the stack hasn't both it and the plugin, or Dolphin isn't approved. */
export async function game(page) {
  await needsPlugin(page, PLUGIN);
  const row = await titleWithFile(page, GAME);
  test.skip(!row, 'the library has no free GameCube game');
  return row;
}

/** `row` launched: its overlay, frame, player, stage and picture. */
export async function open(page, row) {
  const { overlay, frame } = await openViewer(page, row, 'Launch');
  return { overlay, frame, ...sessionPlayer(frame) };
}

/** Waits until the game in `frame` runs, its picture as large as asked for. */
export async function connected(frame) {
  await running(frame, STARTS);
  await pictured(sessionPlayer(frame).player, '960×720');
}
