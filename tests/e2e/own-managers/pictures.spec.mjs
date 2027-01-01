// The listings' pictures (run.sh --pictures): each program there was, as
// palantarr shows it, with films on their way.
import { screen } from '@palantarr/e2e';

import { closeReader } from '../android/steps.mjs';
import { shoot, shootTitle, shootView, TAKEN_AT } from '../scenario/pictures.mjs';
import { fetchingAt } from './managers.mjs';
import { askedFor, expect, test, titleOf } from './steps.mjs';

test.use(TAKEN_AT);

const [bunny, sintel, pioneer] = ['bunny', 'sintel', 'pioneer'].map((name) => titleOf(name).title);

test('the download client, and Activity', async ({ admin, viewer }) => {
  test.setTimeout(300_000);
  // Slowly enough that the first is still on its way beside the second.
  await fetchingAt(256 * 1024);
  await shootView(admin, 'qbittorrent-integration', 'downloads', 'palantarr-qbittorrent-downloads', 'qbittorrent-integration-downloads', async (view) => {
    await expect(view.getByRole('button', { name: /^(Pause|Resume)$/ }).first()).toBeVisible();
  });
  const second = titleOf('tears');
  await askedFor(viewer, admin, second.type, second);
  await shootView(admin, 'activity', 'activity', 'palantarr-activity', 'activity-downloads', async (view) => {
    // Each once, though the manager lists it too, once it has looked; and
    // both under way.
    await expect(async () => {
      await view.getByRole('button', { name: 'Refresh', exact: true }).click();
      await expect(view.getByText('also in Radarr')).toHaveCount(2, { timeout: 5000 });
      await expect(view.getByText('downloading', { exact: true })).toHaveCount(2, { timeout: 5000 });
    }).toPass({ timeout: 150_000 });
    for (const title of ['Elephants', 'Tears']) await expect(view.getByText(title)).toHaveCount(1);
  });
  await shootView(admin, 'activity', 'history', 'palantarr-history', 'activity-history', async (view) => {
    await expect(view.locator('.row').first()).toBeVisible();
  });
});

test('the managers, and the media server', async ({ admin }) => {
  await shootTitle(admin, 'movie', bunny, 'radarr-integration-film');
  await shootTitle(admin, 'series', pioneer, 'sonarr-integration-series');
  const panel = await shootTitle(admin, 'movie', sintel, 'jellyfin-integration-film');
  await panel.getByRole('button', { name: 'Play', exact: true }).click();
  const video = (await screen(admin, 'palantarr-player')).locator('video');
  await video.evaluate((v) => { v.currentTime = 24; });
  await expect.poll(() => video.evaluate((v) => (v.seeking ? 0 : v.currentTime))).toBeGreaterThan(25);
  await shoot(admin, 'jellyfin-integration-playing');
  await closeReader(admin);
});
