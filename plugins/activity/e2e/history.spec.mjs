// History: a newest-first timeline of grabbed, imported, failed and deleted events, merged from every plugin offering `history`. Opened from the sidebar's History.
// Entries to fill in (test.fixme), from plain use to its edges.
import { test, expect, fakeApp, needsPlugin, openView, screen } from '@palantarr/e2e';
import { CHOSEN, EMPTY, HISTORY, HISTORY_CALL, NOT_LOADED, ROW } from './history.selectors.mjs';

test.describe('History', () => {
  test.beforeEach(({ page }) => needsPlugin(page, 'activity'));

  test.describe('use', () => {
    test('Each of Grabbed, Imported, Failed and Deleted leaves only that event\'s rows, its button highlighted; All brings every one back', async ({ page }) => {
      const kinds = ['grabbed', 'imported', 'failed', 'deleted'];
      await fakeApp(page, 'activity', {
        history: (_, asked) => ({
          items: kinds.filter((k) => !asked.get('event_type') || k === asked.get('event_type'))
            .map((k) => ({ plugin: 'e2e-shelf', event_type: k, title: `Zine ${k}`, at: '2027-02-01T10:00:00Z' })),
          failures: [],
        }),
      });
      await openView(page, 'activity', 'history');
      const history = await screen(page, HISTORY);
      const button = (name) => history.getByRole('button', { name, exact: true });
      await expect(button('All')).toHaveClass(CHOSEN);
      await expect(history.locator(ROW)).toHaveCount(kinds.length);
      for (const kind of kinds) {
        const name = kind[0].toUpperCase() + kind.slice(1);
        await button(name).click();
        await expect(history.locator(ROW)).toHaveCount(1);
        await expect(history.locator(ROW)).toContainText(`Zine ${kind}`);
        await expect(button(name)).toHaveClass(CHOSEN);
      }
      await button('All').click();
      await expect(history.locator(ROW)).toHaveCount(kinds.length);
    });
    test('Refresh reloads with the filters kept', async ({ page, errors }) => {
      await openView(page, 'activity', 'history');
      const history = await screen(page, HISTORY);
      const loaded = history.locator(ROW).or(history.getByText(EMPTY)).first();
      await expect(loaded).toBeVisible();
      await history.getByRole('button', { name: 'Grabbed', exact: true }).click();
      await expect(loaded).toBeVisible();
      const asked = page.waitForRequest((r) => r.url().includes(HISTORY_CALL));
      await history.getByRole('button', { name: 'Refresh' }).click();
      const url = new URL((await asked).url());
      expect(url.pathname).toBe(HISTORY_CALL);
      expect(Object.fromEntries(url.searchParams)).toEqual({ event_type: 'grabbed', limit: '100' });
      await expect(loaded).toBeVisible();
      await expect(history.getByRole('button', { name: 'Grabbed', exact: true })).toHaveClass(CHOSEN);
      await expect(history.getByText(NOT_LOADED)).toHaveCount(0);
      errors.expectNone();
    });
  });

  test.describe('edges', () => {
    // needs: no history plugin live
    test('With no events the page shows "No history events match these filters." and the filter buttons still work', async ({ page }) => {
      await page.route(`**${HISTORY_CALL}*`, (route) => route.fulfill({ json: { items: [], failures: [] } }));
      await openView(page, 'activity', 'history');
      const history = await screen(page, HISTORY);
      await expect(history.getByText(EMPTY)).toBeVisible();
      await history.getByRole('button', { name: 'Failed', exact: true }).click();
      await expect(history.getByRole('button', { name: 'Failed', exact: true })).toHaveClass(CHOSEN);
    });
    // needs: the activity plugin's history route failing
    test('When history can\'t be read the page shows "Couldn\'t load history: …"', async ({ page }) => {
      await page.route(`**${HISTORY_CALL}*`, (route) => route.fulfill({ status: 502, json: { error: 'history down' } }));
      await openView(page, 'activity', 'history');
      const history = await screen(page, HISTORY);
      await expect(history.getByText(NOT_LOADED)).toBeVisible();
    });
  });

  test.describe('who sees what', () => {
    test('An ordinary user sees the same History as an admin, with no controls missing', async ({ as }) => {
      const page = await as('user');
      await page.route(`**${HISTORY_CALL}*`, (route) => route.fulfill({ json: { items: [], failures: [] } }));
      await openView(page, 'activity', 'history');
      const history = await screen(page, HISTORY);
      await expect(history.getByRole('button', { name: 'All', exact: true })).toBeVisible();
      await expect(history.getByRole('button', { name: 'Refresh' })).toBeVisible();
    });
  });
});
