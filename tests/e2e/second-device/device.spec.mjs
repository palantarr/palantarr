// A second device, new, connected to the server: set up in its own page to
// keep the games, and their saves, as ordinary files.

import { keepOffline, openLibrary, openTitle } from '../android/steps.mjs';
import { GAMES, SAVES, files, folder } from './sides.mjs';
import { expect, expected, goesBothWays, inUse, nowExpected, play, pluginPanel, saveInBrowser, saveSettings, settled, syncNow, test } from './steps.mjs';

test.describe.configure({ mode: 'serial' });

test("the device installs Device folders, and is given its folders", async ({ device }) => {
  await folder(GAMES.here);
  await folder(SAVES.here);
  await device.goto('/app.html#plugins');
  await expect(device.locator('main')).toContainText('Ready for offline: EmulatorJS and Library.', { timeout: 60_000 });
  await device.getByRole('button', { name: 'Install', exact: true }).click();
  await expect(device.locator('main')).toContainText('Device folders is installed here.', { timeout: 60_000 });

  const panel = await pluginPanel(device, 'Device folders');
  await panel.getByRole('button', { name: 'Approve' }).click();
  await expect(panel.getByRole('button', { name: 'Revoke' })).toBeVisible();
  await panel.locator('.plugin-setting').first().getByRole('button', { name: '+ Add entry' }).click();
  await panel.getByLabel('Media type *').selectOption({ label: 'Games' });
  await panel.getByLabel('Folder *').fill(GAMES.there);
  await panel.getByLabel('Layout').fill('{platform}/{file}');
  await saveSettings(device, panel);
  await inUse(device, 'Device folders', 'Folders');

  const emulator = await pluginPanel(device, 'EmulatorJS');
  await emulator.getByLabel('Saves folder').fill(SAVES.there);
  await saveSettings(device, emulator);
  await inUse(device, 'EmulatorJS', 'Saves folder');

  await expect(await syncNow(device)).toContainText('What default keeps offline is synced by itself.');
});

test('games kept offline arrive in the folder, byte for byte', async ({ device }) => {
  const { games } = await expected();
  for (const title of ['ucity', 'shocklobster']) {
    await keepOffline(await openTitle(device, await openLibrary(device, 'game'), title));
  }
  await expect.poll(() => files(GAMES.here), { message: 'the games on the device', timeout: 60_000 }).toEqual(games);
});

test('a save made in the browser is a file on the device, once played there', async ({ server, device }) => {
  const all = await expected();
  all.saves.ucity = await saveInBrowser(server, 'ucity');
  await nowExpected(all);
  // Whose the folder is: the first to play here since it was set.
  await play(device, 'ucity');
  await settled(server, device);
});

test('a save goes from the browser to the device, and from a program there back', async ({ server, device }) => {
  await goesBothWays(server, device, { inBrowser: 'shocklobster', byProgram: 'ucity' });
});
