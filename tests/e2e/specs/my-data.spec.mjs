// Your settings' Your data: all that's kept for the signed-in user, taken away as a file and brought back.
// Opened by the user's name at the sidebar's foot.
import { readFile } from 'node:fs/promises';

import { test, expect } from '@palantarr/e2e';
import { USER_NAME } from './shell.selectors.mjs';
import { parted } from './my-data.selectors.mjs';

const TAKE = 'Download my data';
const ARCHIVE_API = '**/api/v1/my-data/archive?*';

/** The card, in Your settings opened on `page`, once it says what's kept. */
async function yourData(page) {
  await page.goto('/app.html#home');
  await page.locator(USER_NAME).click();
  const card = page.getByRole('dialog', { name: 'Your settings' }).locator('.card', { has: page.getByRole('heading', { name: 'Your data', exact: true }) });
  await expect(card).toContainText(/about .*iB|about \d+ B|Nothing is kept/);
  return card;
}

/** Downloads it by the card's button: its bytes. */
async function taken(page, card) {
  const saved = page.waitForEvent('download');
  await card.getByRole('button', { name: TAKE }).click();
  const download = await saved;
  expect(download.suggestedFilename()).toMatch(/^my-data-\d{4}-\d\d-\d\d\.zip$/);
  return readFile(await download.path());
}

const bring = (card, buffer) => card.getByLabel('The file of your data')
  .setInputFiles({ name: 'my-data.zip', mimeType: 'application/zip', buffer });

test.describe('Your data', () => {
  test.describe('use', () => {
    test('Download my data saves a file readable without palantarr, and Bring it back… leaves what was changed since as it is', async ({ as }) => {
      const page = await as('user');
      // A key of this run's own: other tests change the same user's settings.
      const probe = `e2e_data_${Date.now()}_${Math.random().toString(36).slice(2)}`;
      const set = (value) => page.request.patch('/api/v1/settings', { data: { [probe]: value } });
      try {
        await set('kept');
        const card = await yourData(page);
        const file = await taken(page, card);
        await expect(card.getByRole('status')).toContainText('Downloaded: ');
        // Stored as they are: a text editor finds it.
        for (const inIt of [probe, 'settings.json', 'README.txt', 'palantarr-my-data']) expect(file.includes(inIt), inIt).toBe(true);

        await set('changed since');
        await bring(card, file);
        await expect(card.getByRole('status')).toContainText('changed or removed here since');
        expect((await (await page.request.get('/api/v1/settings')).json())[probe]).toBe('changed since');
      } finally {
        await set(null);
      }
    });
    test('What\'s unticked is left out of the file, a plugin with all it keeps', async ({ page }) => {
      await parted(page);
      const card = await yourData(page);
      await card.getByText('Everything goes in it').click();
      await card.getByRole('checkbox', { name: 'Settings' }).uncheck();
      await card.getByRole('checkbox', { name: 'Probe' }).uncheck();
      await expect(card.getByRole('checkbox', { name: 'Saved games' })).toBeDisabled();
      const asked = page.waitForRequest(ARCHIVE_API);
      const file = await taken(page, card);
      expect(new URL((await asked).url()).searchParams.get('leave_out')).toBe('@settings,probe');
      expect(file.includes('you left it out')).toBe(true);
    });
    test('What was brought back and waits for its title is listed, and Look again asks for it', async ({ page }) => {
      const waiting = [{ title: 'Orbit Line', media_type: 'probe', why: 'no title here has one of its ids', things: 2 }];
      await page.route(/\/api\/v1\/my-data$/, async (route) => {
        const response = await route.fetch();
        await route.fulfill({ response, json: { ...(await response.json()), waiting } });
      });
      const card = await yourData(page);
      await expect(card).toContainText('Orbit Line (2 things): no title here has one of its ids');
      await page.unroute(/\/api\/v1\/my-data$/);
      await card.getByRole('button', { name: 'Look again' }).click();
      await expect(card.getByRole('status')).toContainText('Nothing new was in it.');
      await expect(card.getByText('Orbit Line')).toHaveCount(0);
    });
  });

  test.describe('edges', () => {
    test('A download that fails says why, and its Retry downloads', async ({ page }) => {
      await page.route(ARCHIVE_API, (route) => route.fulfill({ status: 500, json: { error: 'storage failed' } }), { times: 1 });
      const card = await yourData(page);
      await card.getByRole('button', { name: TAKE }).click();
      await expect(card.getByRole('status')).toContainText('It didn\'t finish: storage failed');
      const saved = page.waitForEvent('download');
      await card.getByRole('button', { name: 'Retry' }).click();
      await saved;
      await expect(card.getByRole('status')).toContainText('Downloaded: ');
    });
    test('A file that isn\'t one of someone\'s data is refused, and changes nothing', async ({ page }) => {
      const card = await yourData(page);
      await bring(card, Buffer.from('a photo, or anything else that is no archive'));
      await expect(card.getByRole('status')).toContainText('it isn\'t an archive palantarr made');
    });
    test('A plugin that couldn\'t say what it holds is named, with a Retry that asks again', async ({ page }) => {
      await page.route(/\/api\/v1\/my-data$/, async (route) => {
        const response = await route.fetch();
        await route.fulfill({ response, json: { ...(await response.json()), unasked: [{ plugin: 'probe', error: 'timed out' }] } });
      }, { times: 1 });
      const card = await yourData(page);
      await expect(card).toContainText('What these hold of you would be missing: probe (timed out).');
      await card.getByRole('button', { name: 'Retry' }).click();
      await expect(card.getByText('would be missing')).toHaveCount(0);
    });
  });
});
