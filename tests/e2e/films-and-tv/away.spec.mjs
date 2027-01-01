// The source gone for longer than a download is tried: what was fetched from
// it is left for later, not turned down for good.
import { expect, openView, screen } from '@palantarr/e2e';

import { test, titleOf } from './steps.mjs';

/** The tries of a download take 155 s, each asking a source that's gone. */
const TRIED = 240_000;

test("a download given up on says when it's tried again", async ({ admin }) => {
  const { title } = titleOf('pioneer');
  await expect(async () => {
    await admin.goto('/app.html#home');
    await openView(admin, 'activity', 'history');
    const history = await screen(admin, 'palantarr-history');
    const row = history.locator('.row', { hasText: title }).filter({ hasText: /HTTP download failed.*; not tried again until/ });
    await expect(row.first()).toBeVisible({ timeout: 3000 });
  }).toPass({ timeout: TRIED, intervals: [5000] });
});
