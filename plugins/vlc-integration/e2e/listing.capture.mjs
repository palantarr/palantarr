// The listing's screenshots (registry/screenshots/vlc-*.png), of a stack with the test disc: no test run takes them. With E2E_SHOTS, the folder to write to:
//   npx playwright test -c <a config whose testMatch is '**/*.capture.mjs'>
import path from 'node:path';

import { test, changes, closeSession, still } from '@palantarr/e2e';
import { SESSIONS, connected, disc, fromTheStart, open } from './disc.selectors.mjs';

const SHOTS = process.env.E2E_SHOTS || 'results';

test('The disc\'s menu, its film and the popup menu over it', async ({ page }) => {
  test.setTimeout(180_000);
  await fromTheStart(page);
  const { overlay, frame, player, stage, canvas } = await open(page, await disc(page));
  const shoot = (name) => page.screenshot({ path: path.join(SHOTS, `vlc-${name}.png`) });
  await connected(frame);
  await still(canvas);
  await shoot('disc-menu');
  await stage.focus();
  await changes(canvas, 0.2, () => page.keyboard.press('Enter'));
  // Past its titles, to a scene.
  for (let i = 0; i < Number(process.env.E2E_SKIPS || 6); i += 1) {
    await page.keyboard.press('KeyL');
    await page.waitForTimeout(700);
  }
  await page.waitForTimeout(2000);
  await shoot('film');
  await page.keyboard.press('KeyP');
  await page.waitForTimeout(1500);
  await shoot('popup-menu');
  await closeSession(page, overlay, SESSIONS);
});
