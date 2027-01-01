// The app with the requests plugin swapped for another of another id
// (tests/stack/tests/swapped_requests.rs, which swaps it on a real server).
// What's left names neither.
import { readFileSync } from 'node:fs';

import { test, expect, needsPlugin, openItem, openView, screen } from '@palantarr/e2e';
import { viewLink } from './screens.selectors.mjs';
import { swapPlugin } from './swapping.mjs';

const GONE = 'palantarr-requests';
const OTHER = 'other-requests';
const ELEMENT = 'x-other-ask';
const SWAPPED = {
  id: OTHER,
  name: 'Other requests',
  adds: {
    fills: ['item.action', 'item.row_action'].map((slot) => ({
      plugin: OTHER, id: slot, slot, label: 'Ask', order: 0, media_types: ['*'],
      content: { kind: 'component', ui: { module: 'asks.js', element: ELEMENT } },
    })),
    // A framed screen has no place for what others add to it.
    in_app: ['search', OTHER],
  },
  modules: { 'asks.js': readFileSync(new URL('../../stack/ui/asks.js', import.meta.url), 'utf8') },
};
/** A title someone takes requests for, as a search finds it. */
const ZINE = { plugin: 'e2e-shelf', media_type: 'e2e-zine', id: '1', title: 'Lantern Hours', in_library: false, fields: {} };

test.describe('The requests plugin swapped for another', () => {
  let asked = [];
  let sent = [];
  // `errors` from here on: what goes wrong as the page opens too.
  test.beforeEach(async ({ page, errors: _watching }) => {
    asked = await swapPlugin(page, GONE, SWAPPED);
    sent = [];
    await page.route(`**/api/v1/plugins/${OTHER}/app/asks`, (route) => {
      sent.push(route.request().postDataJSON());
      return route.fulfill({ json: { status: 'approved' } });
    });
  });
  test.afterEach(async ({ errors }) => {
    expect(asked, 'asked of the plugin that is gone').toEqual([]);
    errors.expectNone();
  });

  const THING = { plugin: 'e2e-shelf', media_type: 'e2e-zine', item_id: '1', title: 'Lantern Hours' };

  test("An item's action is the new one's, and asks it", async ({ page }) => {
    await openItem(page, ZINE);
    const action = await screen(page, ELEMENT);
    await action.getByRole('button', { name: 'Ask for Lantern Hours' }).click();
    await expect(action.getByText('Asked for: approved')).toBeVisible();
    expect(sent).toEqual([THING]);
  });

  test("A search row's action is the new one's, and asks it", async ({ page }) => {
    await needsPlugin(page, 'search');
    await page.route(/\/api\/v1\/search(\?|$)/, (route) => route.fulfill({ json: { results: [ZINE], failures: [] } }));
    await openView(page, 'search', 'search', { q: 'zine' });
    const row = await screen(page, ELEMENT);
    await row.getByRole('button', { name: 'Ask for Lantern Hours' }).click();
    await expect(row.getByText('Asked for: approved')).toBeVisible();
    expect(sent).toEqual([THING]);
  });

  test('Home and the sidebar open without it', async ({ page }) => {
    await page.goto('/app.html#home');
    await expect(page.locator('.sidebar')).toBeVisible();
    await expect(page.locator('main .home-stat, main .card').first()).toBeVisible();
    await expect(page.locator(viewLink(GONE, 'requests'))).toHaveCount(0);
  });
});
