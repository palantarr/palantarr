// TV releases: the Releases action on a series's inspector (search the indexers, Grab, Blocklist), and the TV library Home widget. Opened by opening a series from the library or search, as an admin.
import { test, expect, needsPlugin } from '@palantarr/e2e';
import { releasesOn } from '@palantarr/manager-e2e';

const MANAGER = { plugin: 'palantarr-tv', kind: 'series', element: 'palantarr-series-releases' };

test.describe('TV releases', () => {
  test.beforeEach(({ page }) => needsPlugin(page, 'palantarr-tv'));
  test.describe('use', () => {
    test('Releases needs a season, and searches it, specials (0) too, or one episode of it', async ({ page }) => {
      const asked = [];
      const { action } = await releasesOn(page, MANAGER, { releases: (_, query) => { asked.push(Object.fromEntries(query)); return { releases: [], failures: [] }; } });
      const search = action.getByRole('button', { name: 'Releases', exact: true });
      await search.click();
      await expect(page.locator('#toast')).toContainText('Season is needed');
      expect(asked).toEqual([]);
      await action.getByPlaceholder('Season').fill('0');
      await search.click();
      await expect.poll(() => asked).toEqual([{ id: 'e2e-1', season: '0' }]);
      await action.getByPlaceholder('Episode').fill('4');
      await search.click();
      await expect.poll(() => asked.at(-1)).toEqual({ id: 'e2e-1', season: '0', episode: '4' });
    });
    test('Clicking the TV library widget opens the series library', async ({ page }) => {
      const body = await (await page.request.get('/api/v1/fills/palantarr-tv/tv-summary')).json();
      expect(body.kind).toBe('stat');
      expect(body.link).toBe('#view?reads=library&type=series');
    });
  });

  test.describe('who sees what', () => {
    test('An ordinary user sees the TV library widget\'s counts', async ({ as }) => {
      expect((await (await as('user')).request.get('/api/v1/fills/palantarr-tv/tv-summary')).status()).toBe(200);
    });
  });
});
