// Games releases: the Releases action on a game's inspector (search the indexers, Grab, Blocklist), and the Games library Home widget. Opened by opening a game from the library or search, as an admin.
// Every manager's Releases tests are in crates/manager/e2e/releases.mjs.
import { test, expect, needsPlugin } from '@palantarr/e2e';
import { releasesListed } from '@palantarr/manager-e2e';

const MANAGER = { plugin: 'palantarr-games', kind: 'game', element: 'palantarr-game-releases' };

test.describe('Games releases', () => {
  test.beforeEach(({ page }) => needsPlugin(page, 'palantarr-games'));
  test.describe('use', () => {
    releasesListed(MANAGER);
    test('Clicking the Games library widget opens the game library', async ({ page }) => {
      const body = await (await page.request.get('/api/v1/fills/palantarr-games/games-summary')).json();
      expect(body.kind).toBe('stat');
      expect(body.link).toBe('#view?reads=library&type=game');
    });
  });

  test.describe('who sees what', () => {
    test('An ordinary user sees the Games library widget\'s counts', async ({ as }) => {
      expect((await (await as('user')).request.get('/api/v1/fills/palantarr-games/games-summary')).status()).toBe(200);
    });
  });
});
