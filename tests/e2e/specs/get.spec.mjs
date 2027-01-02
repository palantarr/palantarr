// Where people get the app (/get/, open without signing in): this device's file first, as listed, and the ways to it.
import { createHash } from 'node:crypto';
import { createReadStream } from 'node:fs';

import { test, expect } from '@palantarr/e2e';

/** A page of someone's who isn't signed in, on a device by its browser's name. */
async function stranger(browser, userAgent, use) {
  const context = await browser.newContext({ storageState: { cookies: [], origins: [] }, ...(userAgent ? { userAgent } : {}) });
  try {
    await use(await context.newPage());
  } finally {
    await context.close();
  }
}

const ANDROID = 'Mozilla/5.0 (Linux; Android 16; Pixel 9) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0 Mobile Safari/537.36';
const MAC = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/19.0 Safari/605.1.15';

test.describe('Get the app', () => {
  test('Signed out, a file downloads and is the one listed', async ({ browser, baseURL }) => {
    const { host, origin } = new URL(baseURL);
    await stranger(browser, null, async (page) => {
      test.setTimeout(120_000); // its files are checked first, and they're large
      const listing = async () => (await page.request.get(`${origin}/get/files.json`)).json();
      await expect.poll(async () => !!(await listing()).checking, { message: 'the files being checked', timeout: 60_000 }).toBe(false);
      const { files } = await listing();
      test.skip(!files.length, 'this stack offers no app files');
      await page.goto(`${origin}/get/`);
      await expect(page.locator('#server')).toHaveText(host);
      await expect(page.getByRole('img', { name: 'This page, to scan with a phone' })).toBeVisible();
      await expect(page.getByRole('heading', { level: 2 }).first()).toHaveText('Linux and Steam Deck: this device');
      const file = page.locator('.file').first();
      const [download] = await Promise.all([page.waitForEvent('download'), file.getByRole('link').click()]);
      expect(download.suggestedFilename()).toMatch(/^palantarr\.(apk|AppImage|exe|msi|dmg)$/);
      const hash = createHash('sha256');
      for await (const chunk of createReadStream(await download.path())) hash.update(chunk);
      await expect(file.locator('.checksum code')).toHaveText(hash.digest('hex'));
    });
  });

  test('A phone gets its own file first, and no code to scan', async ({ browser, baseURL }) => {
    await stranger(browser, ANDROID, async (page) => {
      await page.goto(`${new URL(baseURL).origin}/get/`);
      await expect(page.getByRole('heading', { level: 2 }).filter({ visible: true }).first()).toHaveText('Android: this device');
      await expect(page.locator('#phone')).toBeHidden();
    });
  });

  test('a_platform_without_a_file_has_no_link', async ({ browser, baseURL }) => {
    await stranger(browser, MAC, async (page) => {
      await page.route('**/get/files.json', (route) => route.fulfill({ json: { files: [] } }));
      await page.route('**/get/clients.json', (route) => route.fulfill({ json: { clients: [] } }));
      await page.goto(`${new URL(baseURL).origin}/get/`);
      await expect(page.locator('#apps section').first()).toContainText("There's no file for Mac here.");
      await expect(page.locator('#apps').getByRole('link')).toHaveCount(0);
    });
  });

  test('While the files are checked the page says so, never that there are none, with Retry', async ({ browser, baseURL }) => {
    await stranger(browser, ANDROID, async (page) => {
      await page.route('**/get/files.json', (route) => route.fulfill({ json: { files: [], checking: true } }), { times: 1 });
      await page.goto(`${new URL(baseURL).origin}/get/`);
      await expect(page.locator('#apps')).toContainText('being checked');
      await expect(page.locator('#apps')).not.toContainText("There's no file");
      await page.getByRole('button', { name: 'Retry' }).click();
      await expect(page.locator('#apps section').first()).toBeVisible();
    });
  });

  test('A listing that fails says so, and can be tried again', async ({ browser, baseURL }) => {
    await stranger(browser, null, async (page) => {
      await page.route('**/get/files.json', (route) => route.fulfill({ status: 502 }), { times: 1 });
      await page.goto(`${new URL(baseURL).origin}/get/`);
      await expect(page.getByRole('alert')).toContainText('the server answered 502');
      await page.getByRole('button', { name: 'Try again' }).click();
      await expect(page.locator('#apps section').first()).toBeVisible();
    });
  });

  test('An invite\'s page and the user menu lead there', async ({ page, browser, baseURL }) => {
    const { origin } = new URL(baseURL);
    await stranger(browser, null, async (invitee) => {
      await invitee.goto(`${origin}/invite/reading`);
      await invitee.getByRole('link', { name: 'get the app from this server' }).click();
      await expect(invitee.getByRole('heading', { level: 1 })).toHaveText('Get the app');
    });
    await page.goto('/app.html#home');
    await page.locator('#get-app').click();
    await expect(page.getByRole('heading', { level: 1 })).toHaveText('Get the app');
  });
});
