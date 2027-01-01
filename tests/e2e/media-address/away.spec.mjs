// With the media address gone: what the device kept plays all the same, and
// a browser that trusts it says what's out of reach.
import { test } from '@playwright/test';

import { DEVICE, RESOLVES, trusting } from './places.mjs';
import { SAID, expect, film, plays } from './steps.mjs';

test.use({ launchOptions: { args: [RESOLVES, ...trusting()] } });

test('the film kept on the device plays', async ({ browser }) => {
  const page = await browser.newPage({ baseURL: DEVICE });
  await plays(page);
  await page.close();
});

test('a browser says what is out of reach', async ({ page }) => {
  await (await film(page)).getByRole('button', { name: 'Play', exact: true }).click();
  const overlay = page.locator('.viewer-overlay');
  await expect(overlay.frameLocator('iframe').getByText(SAID).or(overlay.getByText(SAID)).first()).toBeVisible();
});
