// A browser on a device that trusts the certificate: the film comes from the
// media address, whole and in parts, and nothing else does.
import { readFile } from 'node:fs/promises';

import { test } from '@playwright/test';

import { digestOf, sha256 } from '../scenario/files.mjs';
import { FILE, MEDIA, RESOLVES, trusting } from './places.mjs';
import { card, download, expect, grantsAsked, plays, served } from './steps.mjs';

test.use({ launchOptions: { args: [RESOLVES, ...trusting()] } });

test('the film plays from the media address, and from nowhere else', async ({ page }) => {
  const asked = grantsAsked(page);
  const on = await card(page);
  await on.getByRole('button', { name: 'Try it from here' }).click();
  await expect(on.getByRole('status')).toHaveText('This device gets to it.');
  await plays(page);
  expect([...new Set(asked)]).toEqual([MEDIA]);
});

test('it downloads from there, byte for byte, under its own name', async ({ page }) => {
  const asked = grantsAsked(page);
  const saving = page.waitForEvent('download');
  await download(page);
  const saved = await saving;
  expect(saved.suggestedFilename()).toBe('Sintel Trailer.mp4');
  expect(sha256(await readFile(await saved.path()))).toBe(await digestOf(FILE));
  expect([...new Set(asked)]).toEqual([MEDIA]);
});

test('the media address answers grants alone, and is sent nobody\'s login', async ({ playwright }) => {
  const outside = await playwright.request.newContext({ baseURL: MEDIA, ignoreHTTPSErrors: true });
  for (const path of ['/', '/app.html', '/env.js', '/api/v1/plugins', '/api/v1/media-address', '/api/v1/library/page']) {
    expect((await outside.get(path)).status(), path).toBe(404);
  }
  await outside.dispose();
  const grants = (await served()).filter((s) => s.path.startsWith('/api/v1/asset-grants/') && s.sent > 0);
  expect(grants.length).toBeGreaterThan(0);
  expect(grants.filter((s) => s.login)).toEqual([]);
});
