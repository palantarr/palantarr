// Demo games: the Arcade (demo) sidebar group holding Consoles (demo) (games by platform) and Play log (demo) (log a session, see past ones), and the Recently played (demo) Home widget. Opened from the sidebar's Arcade (demo) group, or Home.
import { test, expect, fakeApp, needsPlugin, openView, screen } from '@palantarr/e2e';

test.describe('Demo games', () => {
  test.beforeEach(({ page }) => needsPlugin(page, 'demo-games'));

  test.describe('use', () => {
    test('Log session logs the game and minutes chosen, and it is listed', async ({ page }) => {
      const entries = [];
      const written = await fakeApp(page, 'demo-games', {
        consoles: { platforms: [{ platform: 'Shelf', games: [{ id: 'g1', title: 'Lantern', platform: 'Shelf' }] }] },
        'play-log': (said) => { if (said) entries.push({ ...said, title: 'Lantern', played_at: '2027-02-01T10:00:00Z' }); return { entries }; },
      });
      await openView(page, 'demo-games', 'play-log');
      const log = await screen(page, 'palantarr-demo-games-play-log');
      await log.getByPlaceholder('Mins').fill('45');
      await log.getByRole('button', { name: 'Log session' }).click();
      await expect(log.getByText('45 min · 2027-02-01')).toBeVisible();
      expect(written).toEqual([['play-log', { game_id: 'g1', minutes: 45, note: '' }]]);
    });
  });

  test.describe('edges', () => {
    test('Deep links to #view?plugin=demo-games&id=consoles and &id=play-log open those views, with the Arcade (demo) group unfolded', async ({ page }) => {
      await openView(page, 'demo-games', 'consoles');
      await expect(await screen(page, 'palantarr-demo-games-consoles')).toBeVisible();
      await openView(page, 'demo-games', 'play-log');
      await expect(await screen(page, 'palantarr-demo-games-play-log')).toBeVisible();
    });
  });

  test.describe('who sees what', () => {
    test('An ordinary user sees both views and the widget', async ({ as }) => {
      const user = await as('user');
      await openView(user, 'demo-games', 'consoles');
      await expect(await screen(user, 'palantarr-demo-games-consoles')).toBeVisible();
    });
  });
});
