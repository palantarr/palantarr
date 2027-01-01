// The app with the library plugin swapped for another of another id
// (tests/other-library, whose own tests swap it on a real server). What's
// left names neither.
import { readFileSync } from 'node:fs';

import { test, expect, needsPlugin, openView, screen } from '@palantarr/e2e';
import { byTypeLinks, viewLink } from './screens.selectors.mjs';
import { swapPlugin } from './swapping.mjs';

const GONE = 'library';
const OTHER = { id: 'other-library', view: 'titles', element: 'x-other-library' };
const MODULE = readFileSync(new URL('../../other-library/ui/titles.js', import.meta.url), 'utf8');

/** The other library, as the server would list it. */
const SWAPPED = {
  id: OTHER.id,
  name: 'Other library',
  adds: {
    views: [{
      plugin: OTHER.id, id: OTHER.view, label: 'Titles', section: 'main', order: -30, by_media_type: true, reads: ['library'],
      ui: { module: 'titles.js', element: OTHER.element },
    }],
  },
  modules: { 'titles.js': MODULE },
};

test.describe('The library plugin swapped for another', () => {
  let asked = [];
  // `errors` from here on: what goes wrong as the page opens too.
  test.beforeEach(async ({ page, errors: _watching }) => {
    await needsPlugin(page, 'demo-books');
    asked = await swapPlugin(page, GONE, SWAPPED);
  });
  test.afterEach(async ({ errors }) => {
    expect(asked, 'asked of the plugin that is gone').toEqual([]);
    errors.expectNone();
  });

  test('The sidebar lists each media type under the new one, and opens its titles', async ({ page }) => {
    await page.goto('/app.html#home');
    const books = page.locator(`${byTypeLinks(OTHER.id, OTHER.view)}[href$="&type=book"]`);
    await expect(books).toBeVisible();
    await expect(page.locator(viewLink(GONE, 'library'))).toHaveCount(0);
    await books.click();
    const titles = await screen(page, OTHER.element);
    await expect(titles.getByText(/^\d+ of \d+ titles$/)).toBeVisible();
    await expect(titles.getByText('Pride and Prejudice').first()).toBeVisible();
  });

  test("A plugin's Home tile leads to the new one, and Back returns Home", async ({ page }) => {
    await page.goto('/app.html#home');
    await page.locator('a.home-stat', { hasText: 'Books wanted (demo)' }).click();
    await expect(page).toHaveURL(new RegExp(`#view\\?plugin=${OTHER.id}&id=${OTHER.view}&type=book$`));
    await expect((await screen(page, OTHER.element)).getByText('Pride and Prejudice').first()).toBeVisible();
    await page.goBack();
    await expect(page).toHaveURL(/#home$/);
  });

  test('Search still finds a title', async ({ page }) => {
    await openView(page, 'search', 'search', { q: 'pride and prejudice' });
    await expect((await screen(page, 'palantarr-search')).getByText('Pride and Prejudice').first()).toBeVisible();
  });
});
