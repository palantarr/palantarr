// What a person does in the scenario, by the words on the screens, and what
// the media address was asked for.
import { readFile } from 'node:fs/promises';

import { expect, screen } from '@palantarr/e2e';

import { openLibrary, openTitle } from '../app/steps.mjs';
import { SETTINGS_BUTTON, SIDEBAR, TOAST } from '../specs/shell.selectors.mjs';
import { FILM } from './places.mjs';

export { expect };

/** What the page shows of a media address it can't get to. */
export const SAID = /Media comes from https:\/\/media\.test:8443, which can't be reached/;

/** The film's panel, in the library of whoever's page this is. */
export async function film(page) {
  await page.goto('/app.html#home');
  await page.reload(); // from Settings, the address is the same: it'd stay open
  await expect(page.locator(SIDEBAR)).toBeVisible();
  return openTitle(page, await openLibrary(page, 'video'), FILM);
}

/** Plays the film until its picture moves, then from further on; closes it. */
export async function plays(page) {
  await (await film(page)).getByRole('button', { name: 'Play', exact: true }).click();
  const video = (await screen(page, 'palantarr-player')).locator('video');
  const at = () => video.evaluate((v) => v.currentTime);
  await video.evaluate((v) => v.play());
  await expect.poll(at, { message: 'playing' }).toBeGreaterThan(0.5);
  expect(await video.evaluate((v) => v.videoWidth), 'its picture').toBeGreaterThan(0);
  await video.evaluate((v) => { v.currentTime = 40; });
  await expect.poll(at, { message: 'playing from further on' }).toBeGreaterThan(40.5);
  await page.getByRole('button', { name: 'Close viewer' }).click();
}

/** Presses Download on the film's file. */
export async function download(page) {
  const panel = await film(page);
  await panel.getByRole('button', { name: '⬇ Download' }).click();
  await panel.getByRole('button', { name: 'Download', exact: true }).click();
}

/** Every request of `page` for a grant's bytes, by origin. */
export function grantsAsked(page) {
  const asked = [];
  page.on('request', (r) => { if (r.url().includes('/api/v1/asset-grants/') && !r.url().endsWith('/-')) asked.push(new URL(r.url()).origin); });
  return asked;
}

/** What the media address has sent so far. */
export async function served() {
  const log = await readFile('/served/served.log', 'utf8');
  return log.trim().split('\n').filter(Boolean).map((l) => JSON.parse(l));
}

/** The Settings card of the media address. */
export async function card(page) {
  await page.goto('/app.html#home');
  await page.locator(SETTINGS_BUTTON).click();
  const found = page.locator('[data-region="card"]').filter({ has: page.getByRole('heading', { name: 'Media address' }) });
  await expect(found.getByRole('button', { name: 'Try it from here' })).toBeVisible();
  return found;
}

/** Sets what happens out of reach, in that card. */
export async function outOfReach(page, how) {
  const on = await card(page);
  await on.getByLabel('When it can’t be reached').first().selectOption(how);
  await on.getByRole('button', { name: 'Save' }).click();
  await expect(page.locator(TOAST)).toContainText('Media address saved');
}
