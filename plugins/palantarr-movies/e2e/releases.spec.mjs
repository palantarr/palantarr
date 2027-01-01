// Movies releases: the Releases action on a film's inspector (search the indexers, Grab, Blocklist), and the Movies library Home widget. Opened by opening a film from the library or search, as an admin.
// Every manager's Releases tests are in crates/manager/e2e/releases.mjs.
import { test, expect, needsPlugin } from '@palantarr/e2e';
import { releasesListed, releasesShared } from '@palantarr/manager-e2e';

const MANAGER = { plugin: 'palantarr-movies', kind: 'movie', element: 'palantarr-movie-releases' };

test.describe('Movies releases', () => {
  test.beforeEach(({ page }) => needsPlugin(page, 'palantarr-movies'));
  test.describe('use', () => {
    releasesListed(MANAGER);
    releasesShared(MANAGER);
    test('Clicking the Movies library widget opens the movie library', async ({ page }) => {
      const body = await (await page.request.get('/api/v1/fills/palantarr-movies/movies-summary')).json();
      expect(body.kind).toBe('stat');
      expect(body.link).toBe('#view?reads=library&type=movie');
    });
  });

  test.describe('who sees what', () => {
    test('An ordinary user sees the Movies library widget\'s counts', async ({ as }) => {
      expect((await (await as('user')).request.get('/api/v1/fills/palantarr-movies/movies-summary')).status()).toBe(200);
    });
  });
});
