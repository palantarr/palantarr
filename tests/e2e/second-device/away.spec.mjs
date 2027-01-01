// The server out of the device's reach, and changes made on both sides.
import { openLibrary } from '../android/steps.mjs';
import { zipped } from './games.mjs';
import { LIBRARY, save, files, SAVES } from './sides.mjs';
import { COPY, answer, expect, expected, nowExpected, saveInBrowser, saveOnDevice, scan, test } from './steps.mjs';

test('with the server away, both sides are played and changed', async ({ server, device }) => {
  await expect.poll(async () => (await answer(device, 'sync/status')).error, { message: "the device's last pass", timeout: 60_000 }).toContain('unreachable');
  const all = await expected();

  // On the server: another game, played there, and one the device has.
  all.games['gb/shock-lobster-3.gb'] = await save(`${LIBRARY.here}/gb/shock-lobster-3.gb`, await zipped('SHOCK_LOBSTER_1_3'));
  await scan(server);
  await expect(await openLibrary(server, 'game')).toContainText('shock-lobster-3');
  all.saves['shock-lobster-3'] = await saveInBrowser(server, 'shock-lobster-3');
  all.saves.ucity = await saveInBrowser(server, 'ucity');

  // On the device: one played in its own page, and the other by a program,
  // so that one was saved on both sides.
  all.saves.shocklobster = await saveInBrowser(device, 'shocklobster');
  all.saves[`ucity${COPY}`] = await saveOnDevice('ucity');
  await expect.poll(() => files(SAVES.here), { message: "the device's own saves, with no server", timeout: 60_000 })
    .toEqual({ 'shocklobster.srm': all.saves.shocklobster, 'ucity.srm': all.saves[`ucity${COPY}`] });
  await nowExpected(all);
});
