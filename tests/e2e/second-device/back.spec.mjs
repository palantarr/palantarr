// The server in reach again: what each side did is on both, and a save
// made on both is there twice until the person chooses.
import { keepOffline, openLibrary, openTitle } from '../android/steps.mjs';
import { COPY, answer, expect, expected, keepTheCopy, nowExpected, settled, syncNow, test } from './steps.mjs';

test.describe.configure({ mode: 'serial' });

test("the server's new game is listed on the device, and kept there", async ({ device }) => {
  await syncNow(device);
  await expect.poll(async () => (await answer(device, 'library/page?media_types=game')).rows.map((r) => r.title), { message: 'the games listed', timeout: 30_000 })
    .toContain('shock-lobster-3');
  await keepOffline(await openTitle(device, await openLibrary(device, 'game'), 'shock-lobster-3'));
});

test('what each side changed is on both, a save made on both kept twice', async ({ server, device }) => {
  await settled(server, device);
});

test('the copy chosen is the save on both sides', async ({ server, device }) => {
  await keepTheCopy(server, 'ucity');
  const all = await expected();
  all.saves.ucity = all.saves[`ucity${COPY}`];
  delete all.saves[`ucity${COPY}`];
  await nowExpected(all);
  await settled(server, device);
});
