// The listing's screenshot (registry/screenshots/dolphin-game.png), of a stack with the free game: no test run takes it. With E2E_SHOTS, the folder to write to:
//   npx playwright test -c <a config whose testMatch is '**/*.capture.mjs'>
import path from 'node:path';

import { test, changes, closeSession } from '@palantarr/e2e';
import { SESSIONS, connected, game, open } from './game.selectors.mjs';

const SHOTS = process.env.E2E_SHOTS || 'results';

test('The game, past its titles', async ({ page }) => {
  test.setTimeout(120_000);
  const { overlay, frame, stage, canvas } = await open(page, await game(page));
  await connected(frame);
  await page.waitForTimeout(3000);
  await stage.focus();
  await changes(canvas, 0.2, () => page.keyboard.press('KeyX', { delay: 150 }));
  await page.waitForTimeout(3000);
  await page.screenshot({ path: path.join(SHOTS, 'dolphin-game.png') });
  await closeSession(page, overlay, SESSIONS);
});
