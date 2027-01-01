// The source gone with a download under way: it says so, and that it's
// tried again; what's here is read meanwhile.
import { openView, screen } from '@palantarr/e2e';

import { expect, expected, read, statusShown, test } from './steps.mjs';
import { COMICS } from './titles.mjs';

test('the download says what went wrong, and that it is tried again', async ({ admin, phone }) => {
  await openView(admin, 'activity', 'activity');
  const activity = await screen(admin, 'palantarr-activity');
  await expect(activity.getByText(/HTTP download failed.*trying again (now|in \d+ s)/).first()).toBeVisible({ timeout: 60_000 });
  expect(await statusShown(phone, COMICS.rockets)).not.toBe('Available');
});

test("what's in the library is read meanwhile", async ({ phone }) => {
  const { places } = await expected();
  expect((await read(phone, COMICS.exciting, 0)).from).toBe(places.user[COMICS.exciting.title]);
});
