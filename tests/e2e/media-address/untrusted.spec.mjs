// A browser on a device that doesn't trust the media address's certificate:
// told in words wherever it matters, or the app's address used, as an admin
// sets it.
import { test } from '@playwright/test';

import { runJob } from '../scenario/steps.mjs';
import { TOAST } from '../specs/shell.selectors.mjs';
import { MEDIA, SERVER } from './places.mjs';
import { SAID, card, download, expect, film, grantsAsked, outOfReach, plays } from './steps.mjs';

test.describe.configure({ mode: 'serial' });

test('the film is found, and the card says this device gets to no media address', async ({ page }) => {
  await page.goto('/app.html#home');
  await runJob(page, 'Scan video library & import downloads');
  const on = await card(page);
  await expect(on).toContainText(MEDIA);
  await on.getByRole('button', { name: 'Try it from here' }).click();
  await expect(on.getByRole('status')).toContainText(SAID);
});

test('playing and downloading say so, with a way to try again', async ({ page }) => {
  const asked = grantsAsked(page);
  const panel = await film(page);
  await panel.getByRole('button', { name: 'Play', exact: true }).click();
  const overlay = page.locator('.viewer-overlay');
  await expect(overlay.frameLocator('iframe').getByText(SAID).or(overlay.getByText(SAID)).first()).toBeVisible();
  await expect(overlay.frameLocator('iframe').getByRole('button', { name: /retry|try again/i }).or(overlay.getByRole('button', { name: /retry|try again/i })).first()).toBeVisible();
  await page.getByRole('button', { name: 'Close viewer' }).click();
  await download(page);
  await expect(page.locator(TOAST)).toContainText(SAID);
  expect(asked, 'nothing is asked of an address out of reach').toEqual([]);
});

test("set to, it uses the app's address instead", async ({ page }) => {
  const asked = grantsAsked(page);
  await outOfReach(page, 'app');
  await plays(page);
  expect([...new Set(asked)]).toEqual([SERVER]);
  await outOfReach(page, 'say');
});
