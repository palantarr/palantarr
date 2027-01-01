// The plugin listings' pictures a scenario's stack is taken of
// (`run.sh --pictures`, each folder's pictures.spec.mjs): written to
// registry/screenshots, as registry/index.yaml names them.
import { expect, openView, screen } from '@palantarr/e2e';

import { TITLE_FILTER } from '../../../plugins/library/e2e/library.selectors.mjs';
import { openLibrary, openTitle } from '../android/steps.mjs';
import { REGISTRY_SHOTS, settled, shoot as shootTo } from '../screenshots/shooting.mjs';
import { INSPECTOR } from '../specs/shell.selectors.mjs';
import { pluginPanel } from './steps.mjs';

export { TAKEN_AT } from '../screenshots/shooting.mjs';

/** Shoots `page` as it is, once nothing in it is loading. */
export async function shoot(page, name) {
  await settled(page);
  for (const frame of page.frames()) await expect(frame.locator('body')).not.toContainText('Loading');
  // What slides in has.
  await page.waitForTimeout(500);
  await shootTo(page, name, REGISTRY_SHOTS);
}

/** The library of `type`, narrowed to the title called `title`, so no other's
 *  artwork is in a picture. */
async function narrowed(page, type, title) {
  await page.goto('/app.html#home');
  const library = await openLibrary(page, type);
  await library.locator(TITLE_FILTER).fill(title);
  // The shelves above what's found go.
  await expect(library.locator('.shelf')).toHaveCount(0);
  return library;
}

/** The panel of the title called `title`, over the library of `type`
 *  narrowed to it. */
export const titlePanel = async (page, type, title) => openTitle(page, await narrowed(page, type, title), title);

/** The picture `name` of that panel. */
export async function shootTitle(page, type, title, name) {
  const panel = await titlePanel(page, type, title);
  await shoot(page, name);
  return panel;
}

/** The view `id` of `plugin`, whose screen is `element`, once `ready`. */
export async function shootView(page, plugin, id, element, name, ready = async () => {}) {
  await page.goto('/app.html#home');
  await openView(page, plugin, id);
  const view = await screen(page, element);
  await expect(view).toBeVisible();
  await ready(view);
  await shoot(page, name);
}

/** The settings of the plugin called `called`, from the plugin store. */
export async function shootSettings(page, called, name) {
  const panel = await pluginPanel(page, called, { inStore: true });
  await expect(panel).not.toContainText('Loading');
  const heading = page.locator(INSPECTOR).getByText('Settings', { exact: true }).first();
  if (await heading.count()) await heading.scrollIntoViewIfNeeded();
  await shoot(page, name);
}
