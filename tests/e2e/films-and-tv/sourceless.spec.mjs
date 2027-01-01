// The source gone with downloads under way: each says so, and that it's
// tried again; what's here plays on.
import { expect, openView, screen } from '@palantarr/e2e';

import { statusShown, test, titleOf, watch } from './steps.mjs';

test('the downloads say what went wrong, and that they are tried again', async ({ admin, viewer }) => {
  await openView(admin, 'activity', 'activity');
  const activity = await screen(admin, 'palantarr-activity');
  await expect(activity.getByText(/HTTP download failed.*trying again in \d+ s/).first()).toBeVisible({ timeout: 60_000 });
  expect(await statusShown(viewer, titleOf('pioneer'))).not.toBe('Available');
});

test("what's in the library plays meanwhile", async ({ viewer }) => {
  await watch(viewer, 'movie', titleOf('bunny'), { from: 0, to: 60 });
});
