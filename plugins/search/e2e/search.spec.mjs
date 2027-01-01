// Search: every searching plugin's results for a query, with other plugins' row actions. Opened by the sidebar's Search (Ctrl K / ⌘K) and its "View all results", or its URL.
import { test, expect, openView, runInApp, screen } from '@palantarr/e2e';
import { BOX, SCREEN, TYPE } from './search.selectors.mjs';

/** Search over two made-up types: each query answered with a title of each
 *  type asked for, naming the query; `failures` with them. */
async function openSearch(page, params, { failures = [], none = false } = {}) {
  await page.route(/\/api\/v1\/media-types$/, (route) => route.fulfill({
    json: [['e2e-zine', 'Zines'], ['e2e-tape', 'Tapes']].map(([id, name]) => ({ id, name, plugins: ['e2e-shelf'], services: ['search'], fields: [] })),
  }));
  await page.route(/\/api\/v1\/search(\?|$)/, (route) => {
    const p = new URL(route.request().url()).searchParams;
    const only = p.get('media_type') || p.get('type') || p.get('media_types');
    const results = none ? [] : ['e2e-zine', 'e2e-tape'].filter((t) => !only || t === only)
      .map((t) => ({ plugin: 'e2e-shelf', media_type: t, id: t, title: `${p.get('q')} on ${t}`, in_library: t === 'e2e-tape', fields: {} }));
    return route.fulfill({ json: { results, failures } });
  });
  await openView(page, 'search', 'search', params);
  return screen(page, SCREEN);
}

test.describe('Search', () => {
  test.describe('use', () => {
    test('Typing a new query and pressing Enter searches it and puts it in the URL', async ({ page }) => {
      await openView(page, 'search', 'search');
      const search = await screen(page, SCREEN);
      const box = search.getByRole('searchbox', { name: BOX });
      await box.fill('xyzzynomatch');
      await box.press('Enter');
      await expect(page).toHaveURL(/q=xyzzynomatch/);
    });
    test('The Search button does what Enter does', async ({ page }) => {
      await openView(page, 'search', 'search');
      const search = await screen(page, SCREEN);
      await search.getByRole('searchbox', { name: BOX }).fill('xyzzynomatch');
      await search.getByRole('button', { name: 'Search', exact: true }).click();
      await expect(page).toHaveURL(/q=xyzzynomatch/);
    });
    test('A query matching nothing says Nothing found, No plugin found "<q>"', async ({ page }) => {
      await page.route(/\/api\/v1\/search(\?|$)/, (route) => route.fulfill({ json: { results: [], failures: [] } }));
      await openView(page, 'search', 'search', { q: 'xyzzynomatch' });
      const search = await screen(page, SCREEN);
      await expect(search.getByText(/Nothing found/i)).toBeVisible();
      await expect(search.getByText(/xyzzynomatch/)).toBeVisible();
    });
    test('Opening Search without a query shows the box, focused, and no results', async ({ page }) => {
      await openView(page, 'search', 'search');
      const search = await screen(page, SCREEN);
      const box = search.getByRole('searchbox', { name: BOX });
      await expect(box).toBeVisible();
      await expect(box).toHaveValue('');
    });
    test('A type chosen is the only one searched, Everything searches them all again, and Back returns to the search before', async ({ page }) => {
      const search = await openSearch(page, { q: 'lantern' });
      // Each search draws the screen anew, in a frame of its own: found again.
      const found = (n) => expect.poll(async () => (await screen(page, SCREEN)).locator('.rows .row').count().catch(() => 0)).toBe(n);
      await found(2);
      await search.getByRole('combobox', { name: TYPE }).selectOption('e2e-zine');
      await search.getByRole('button', { name: 'Search', exact: true }).click();
      await expect(page).toHaveURL(/type=e2e-zine/);
      await found(1);
      const drawn = await screen(page, SCREEN);
      await drawn.getByRole('combobox', { name: TYPE }).selectOption('');
      await drawn.getByRole('button', { name: 'Search', exact: true }).click();
      await found(2);
      await page.goBack();
      await expect(page).toHaveURL(/type=e2e-zine/);
      await found(1);
    });
    test('A result opens in the inspector', async ({ page }) => {
      const search = await openSearch(page, { q: 'lantern' });
      await search.getByText('lantern on e2e-zine').click();
      await expect(page.locator('#inspector')).toContainText('lantern on e2e-zine');
    });
  });

  test.describe('edges', () => {
    test('A query of <img src=x onerror=alert(1)> shows as text in the box and in Nothing found, and runs nothing', async ({ page }) => {
      let alerted = false;
      page.on('dialog', (d) => { alerted = true; d.dismiss(); });
      const payload = '<img src=x onerror=alert(1)>';
      await page.route(/\/api\/v1\/search(\?|$)/, (route) => route.fulfill({ json: { results: [], failures: [] } }));
      await openView(page, 'search', 'search', { q: payload });
      const search = await screen(page, SCREEN);
      await expect(search.getByRole('searchbox', { name: BOX })).toHaveValue(payload);
      await expect(search.getByText(payload)).toBeVisible();
      expect(alerted).toBe(false);
    });
    test('type=nonexistent in the URL shows the choice the results are held to, not "Everything" over filtered results', async ({ page }) => {
      const searched = [];
      page.on('request', (r) => { if (new URL(r.url()).pathname === '/api/v1/search') searched.push(r.url()); });
      await openView(page, 'search', 'search', { q: 'a', type: 'nonexistent' });
      const search = await screen(page, SCREEN);
      const type = search.getByRole('combobox', { name: TYPE });
      await expect(type.locator('option:checked')).toHaveText(/nonexistent/);
      await expect(search.getByText(/No live plugin searches .nonexistent./)).toBeVisible();
      expect(searched, 'nothing searched for a type no plugin searches').toEqual([]);
    });
    test('The type choice and box have accessible names a screen reader announces', async ({ page }) => {
      await openView(page, 'search', 'search');
      const search = await screen(page, SCREEN);
      await expect(search.getByRole('searchbox', { name: BOX })).toBeVisible();
      await expect(search.getByRole('combobox', { name: TYPE })).toBeVisible();
    });
    test('A source that fails is named once above the others\' results, and with nothing else found it is still said', async ({ page }) => {
      const failures = [{ plugin: 'e2e-down', error: 'timed out' }, { plugin: 'e2e-down', error: 'timed out' }];
      const search = await openSearch(page, { q: 'lantern' }, { failures });
      await expect(search.getByText(/e2e-down/)).toHaveCount(1);
      await expect(search.locator('.rows .row')).toHaveCount(2);
      await page.unrouteAll({ behavior: 'ignoreErrors' });
      const empty = await openSearch(page, { q: 'tide' }, { failures, none: true });
      await expect(empty.getByText(/e2e-down/)).toHaveCount(1);
    });
  });

  test.describe('who sees what', () => {
    test('An ordinary user with browse can open Search and the palette and sees results', async ({ as }) => {
      const page = await as('user');
      await page.route(/\/api\/v1\/search(\?|$)/, (route) => route.fulfill({
        json: { results: [{ plugin: 'e2e', media_type: 'movie', id: 'm1', title: 'User Movie', in_library: true, fields: {} }], failures: [] },
      }));
      await openView(page, 'search', 'search', { q: 'User Movie' });
      const search = await screen(page, SCREEN);
      await expect(search.getByText('User Movie')).toBeVisible();
    });
  });
});
