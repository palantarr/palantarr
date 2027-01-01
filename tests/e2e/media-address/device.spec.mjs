// A device keeping a copy, whose own server was told the certificate: its
// page trusts nothing, and never goes to the media address itself.
import { statSync } from 'node:fs';

import { test } from '@playwright/test';

import { keepOffline } from '../app/steps.mjs';
import { DEVICE, FILE } from './places.mjs';
import { expect, film, grantsAsked, plays, served } from './steps.mjs';

test.use({ baseURL: DEVICE });
test.describe.configure({ mode: 'serial' });

/** How much of films the media address has sent. */
const sent = async () => (await served()).filter((s) => s.path.startsWith('/api/v1/asset-grants/')).reduce((n, s) => n + s.sent, 0);

test('the film plays there, its bytes fetched from the media address by the device', async ({ page }) => {
  const [asked, before] = [grantsAsked(page), await sent()];
  await plays(page);
  expect([...new Set(asked)]).toEqual([DEVICE]);
  await expect.poll(sent).toBeGreaterThan(before);
});

test('it is kept there, whole, from the media address', async ({ page }) => {
  const before = await sent();
  await keepOffline(await film(page));
  await expect.poll(sent).toBeGreaterThanOrEqual(before + statSync(FILE).size);
});
