// The listings' pictures (run.sh --pictures): the server's games, and the
// device's folders.
import { shootTitle, shootView, TAKEN_AT } from '../scenario/pictures.mjs';
import { expect, test } from './steps.mjs';

test.use(TAKEN_AT);

test("the server's games and the device's folders", async ({ server, device }) => {
  await shootTitle(server, 'game', 'ucity', 'palantarr-games-game');
  await shootView(device, 'device-sync', 'folders', 'palantarr-device-sync', 'device-sync-folders', async (view) => {
    await expect(view.getByRole('button', { name: 'Sync now' })).toBeVisible();
  });
});
