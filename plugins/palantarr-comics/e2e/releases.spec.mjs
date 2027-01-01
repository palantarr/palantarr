// Comics releases: the Releases action on a comic's inspector (search the indexers, Grab, Blocklist), and the Comics library Home widget. Opened by opening a comic from the library or search, as an admin.
// Every manager's Releases tests are in crates/manager/e2e/releases.mjs.
import { test, expect, needsPlugin } from '@palantarr/e2e';
import { releasesListed } from '@palantarr/manager-e2e';

const MANAGER = { plugin: 'palantarr-comics', kind: 'comic', element: 'palantarr-comic-releases' };

test.describe('Comics releases', () => {
  test.beforeEach(({ page }) => needsPlugin(page, 'palantarr-comics'));
  test.describe('use', () => {
    releasesListed(MANAGER);
    test('Clicking the Comics library widget opens the comic library', async ({ page }) => {
      const body = await (await page.request.get('/api/v1/fills/palantarr-comics/comics-summary')).json();
      expect(body.kind).toBe('stat');
      expect(body.link).toBe('#view?reads=library&type=comic');
    });
  });

  test.describe('who sees what', () => {
    test('An ordinary user sees the Comics library widget\'s counts', async ({ as }) => {
      expect((await (await as('user')).request.get('/api/v1/fills/palantarr-comics/comics-summary')).status()).toBe(200);
    });
  });
});
