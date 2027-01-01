// The listings' pictures (run.sh): the screens that need no upstream, and
// the settings of each other that has no capture of its own.
import { test } from '@playwright/test';
import { expect, openView, openYourSettings, screen } from '@palantarr/e2e';
import { healthy } from '@palantarr/e2e/doctor';
import { approve } from '@palantarr/e2e/grants';

import { DASHBOARD, TILE, TILE_DESCRIPTION, TILE_GROUP, TILE_NAME } from '../../../plugins/dashboard/e2e/dashboard.selectors.mjs';
import { CUSTOM_CSS, EDITOR } from '../../../plugins/custom-css/e2e/custom-css.selectors.mjs';
import { answer } from '../scenario/steps.mjs';
import { shoot, shootSettings } from '../scenario/pictures.mjs';

/** Shown by a screen of their own below, or in the demo's or a scenario's
 *  pictures. */
const SHOWN = ['registry', 'library', 'dashboard', 'custom-css', 'search', 'activity'];

// Nor is any of a palantarr that needs attention: the Doctor's checks may
// be from before the stack was ready.
test.beforeEach(async ({ page }) => {
  await approve(page);
  await healthy(page, { within: 120_000 });
});
test.afterEach(({ page }) => healthy(page));

const TILES = [
  ['Photos', 'Media', 'Albums and backups'], ['Radio', 'Media', 'Stations and recordings'],
  ['Recipes', 'Home', 'What to cook'], ['Heating', 'Home', 'Rooms and schedules'],
  ['Backups', 'Machines', 'Last night\'s run'], ['Printer', 'Machines', 'Queue and ink'],
];

test('Services, with tiles added', async ({ page }) => {
  await page.goto('/app.html#home');
  await openView(page, 'dashboard', 'services');
  const board = await screen(page, DASHBOARD);
  await board.getByRole('button', { name: 'Edit tiles' }).click();
  for (const [name, group, description] of TILES) {
    // The list reading itself again empties what's typed: typed again.
    await expect(async () => {
      await board.locator(TILE_NAME).fill(name);
      await board.locator(TILE_GROUP).fill(group);
      await board.locator(TILE_DESCRIPTION).fill(description);
      await board.getByRole('button', { name: 'Save tile' }).click();
      await expect(board.locator(TILE, { hasText: name }).first()).toBeVisible({ timeout: 5000 });
    }).toPass({ timeout: 30_000 });
  }
  await board.getByRole('button', { name: 'Close editor' }).click();
  await shoot(page, 'dashboard-services');
});

test('Custom CSS, in Your settings', async ({ page }) => {
  await openYourSettings(page);
  const section = await screen(page, CUSTOM_CSS);
  await page.getByRole('heading', { name: /Custom CSS/ }).scrollIntoViewIfNeeded();
  await section.locator(EDITOR).fill(':root {\n  --accent-primary: #2e9e6b;\n}');
  await section.getByRole('checkbox', { name: /Live preview/i }).check();
  // Home is seen behind it.
  await expect(page.locator('.home-widget-err')).toHaveCount(0);
  await shoot(page, 'custom-css-settings');
});

test("each other plugin's settings", async ({ page }) => {
  await page.goto('/app.html#home');
  const plugins = await answer(page, 'plugins');
  for (const { id, name } of plugins.filter((p) => !SHOWN.includes(p.id))) {
    await test.step(id, () => shootSettings(page, name, `${id}-settings`));
  }
});
