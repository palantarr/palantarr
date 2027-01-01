// What a person does in a scenario to set the app up, by the words on its
// screens, and what the app answers.
import { expect, screen } from '@palantarr/e2e';

import { SCREEN as STORE } from '../../../plugins/registry/e2e/store.selectors.mjs';
import { INSPECTOR, TOAST } from '../specs/shell.selectors.mjs';

/** What's asked of the app `page` is open on, answered. */
export const answer = async (page, path) => {
  const res = await page.request.get(`/api/v1/${path}`);
  expect(res.status(), path).toBe(200);
  return res.json();
};

/** The panel of the plugin called `name`, from the Plugins page: the list
 *  of those running, or the plugin store's cards, where it's `inStore`. */
export async function pluginPanel(page, name, { inStore = false } = {}) {
  await page.goto('/app.html#home');
  await page.goto('/app.html#plugins');
  if (inStore) await (await screen(page, STORE)).getByRole('button', { name: `${name} settings`, exact: true }).click();
  else await page.locator('main a.link').getByText(name, { exact: true }).click();
  const panel = page.locator(INSPECTOR);
  await expect(panel.getByRole('heading', { name })).toBeVisible();
  return panel;
}

export async function saveSettings(page, panel) {
  await panel.getByRole('button', { name: 'Save settings' }).click();
  await expect(page.locator(TOAST)).toContainText('saved');
}

/** A setting's label called `label`: its own words, a required one's with
 *  a star. */
export const labelled = (page, label) => page.getByText(new RegExp(`^${label}( \\*)?$`));

/** Waits until the plugin called `name` goes by what's set here for `label`:
 *  it takes what's saved the next time it's heard from. `where` as
 *  `pluginPanel` takes it. */
export async function inUse(page, name, label, where) {
  await expect(async () => {
    const panel = await pluginPanel(page, name, where);
    const head = panel.locator('.plugin-setting-head').filter({ has: labelled(page, label) });
    await expect(head).toContainText('set here', { timeout: 3000 });
  }).toPass({ timeout: 60_000 });
}

/** Runs the scheduled job called `label`, from the page's list of them. */
export async function runJob(page, label) {
  await page.goto('/app.html#home');
  await page.goto('/app.html#doctor');
  await page.locator('.row', { hasText: label }).getByRole('button', { name: 'Run now' }).click();
  await expect(page.locator(TOAST)).toContainText(`${label}: `);
}
