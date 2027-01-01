// The pictures of docs/operating/phone.md, dark: the app's page on the phone,
// with the demo's titles only, and the page the app is got from, in a
// phone's browser. None shows an address but an example's.
import { readFile } from 'node:fs/promises';
import path from 'node:path';

import { devices } from '@playwright/test';

import { COVER } from '../../../../plugins/library/e2e/library.selectors.mjs';
import { ORIGIN, SERVER, expect, test } from '../app.mjs';
import { ADDRESS_LABEL, agreeTo, answer, atStep, lookFor } from '../../specs/setup.steps.mjs';
import { closeReader, keepOffline, openBook, openBooks, read } from '../steps.mjs';

const REPO = path.resolve(import.meta.dirname, '../../../..');
const INTO = path.resolve(REPO, process.env.E2E_GUIDE_DIR || 'docs/assets/screenshots');

/** The screen as it is now, its art drawn, as `phone-<name>.png`. */
async function take(page, name) {
  await expect.poll(() => page.evaluate(() => [...document.images].every((i) => i.complete))).toBe(true);
  await page.evaluate(() => document.fonts.ready);
  await page.screenshot({ path: path.join(INTO, `phone-${name}.png`), animations: 'disabled' });
}

test('get', async ({ browser, server }) => {
  expect(server).toBeTruthy(); // the way to it is open
  const context = await browser.newContext({ ...devices['Pixel 7'], viewport: { width: 412, height: 915 }, colorScheme: 'dark' });
  const page = await context.newPage();
  // The server's own page, at an example's address and with the demo's files.
  const there = 'https://palantarr.example.com';
  await page.route(`${there}/**`, async (route) => {
    const response = await route.fetch({ url: route.request().url().replace(there, ORIGIN) });
    await route.fulfill({ response });
  });
  await page.route(`${there}/get/files.json`, async (route) => {
    await route.fulfill({ contentType: 'application/json', body: await readFile(path.join(REPO, 'web/get/demo.json'), 'utf8') });
  });
  await page.goto(`${there}/get/`);
  await expect(page.getByRole('link', { name: 'Download for Android' })).toBeVisible();
  await take(page, 'get');
  await context.close();
});

test('phone', async ({ app }) => {
  test.slow();
  await app.night(true);
  await answer(app.page, 'Connect to a server');
  await expect(app.page.getByLabel(ADDRESS_LABEL)).toBeVisible();
  await take(app.page, 'address');
  await answer(app.page, '‹ Back');
  await lookFor(app.page, SERVER);
  await agreeTo(app.page, SERVER);
  await atStep(app.page, 'Keep a copy on this device?');
  await take(app.page, 'copy');

  await app.setUpAs({ mode: 'client', server: ORIGIN, keep_copy: true });
  const library = await openBooks(app.page);
  await expect(library.locator(COVER).nth(3)).toBeVisible();
  await take(app.page, 'library');
  const panel = await openBook(app.page, library);
  await keepOffline(panel);
  await take(app.page, 'kept');
  await read(app.page, panel);
  await take(app.page, 'reading');
  await closeReader(app.page);
});
