// The demo's recording of the test disc (.github/demo-media.json): its menu, a scene chosen there, the film and its popup menu. Taken as
// listing.capture.mjs is, of a stack with the test disc; then, in the folder E2E_SHOTS names, ffmpeg makes the clip:
//   ffmpeg -f concat -i recording/pictures.txt -i recording/sound.wav -vf fps=24,scale=1280:-2 -c:v libvpx-vp9 -b:v 0 -crf 40 -g 240 -row-mt 1 -c:a libopus -b:a 64k disc.webm
import path from 'node:path';

import { test, changes, closeSession, still } from '@palantarr/e2e';
import { recordSession } from '@palantarr/e2e/recording';
import { SESSIONS, connected, disc, fromTheStart, open } from './disc.selectors.mjs';

test('The disc\'s menu used, its film and its popup menu', async ({ page }) => {
  test.setTimeout(180_000);
  await fromTheStart(page);
  const recording = await recordSession(page);
  const { overlay, frame, stage, canvas } = await open(page, await disc(page));
  const press = async (key, then) => {
    await page.keyboard.press(key);
    await page.waitForTimeout(then);
  };
  await connected(frame);
  await still(canvas);
  await stage.focus();
  await press('ArrowDown', 900);
  await changes(canvas, 0.02, () => page.keyboard.press('Enter'));
  await page.waitForTimeout(1200);
  await press('ArrowDown', 700);
  await press('ArrowDown', 700);
  await changes(canvas, 0.2, () => page.keyboard.press('Enter'));
  await page.waitForTimeout(9000);
  await press('KeyP', 1500);
  await press('ArrowDown', 700);
  await press('ArrowUp', 700);
  await press('Enter', 6000);
  console.log(recording.save(path.join(process.env.E2E_SHOTS || 'results', 'recording')));
  await closeSession(page, overlay, SESSIONS);
});
