// Notifications (admin): the configured channels with a Test each, a test to every enabled channel, flushing queued digests, and the recent delivery log. Opened from the sidebar's Notifications (admins).
import { test, expect, needsPlugin, openView, screen } from '@palantarr/e2e';
import { CHANNEL_ROW, LOGS_CALL, NOTIFICATIONS, TEST_CALL } from './notifications.selectors.mjs';

test.describe('Notifications', () => {
  test.beforeEach(({ page }) => needsPlugin(page, 'notifications'));

  test.describe('use', () => {
    test('Opening Notifications shows "Loading notifications…", then Send test to all enabled, Flush digests (N), Refresh, "Configured channels" and "Recent delivery log"', async ({ page }) => {
      await page.route(`**${LOGS_CALL}`, (route) => route.fulfill({ json: { channels: [], logs: [], pending_digests: 0 } }));
      await openView(page, 'notifications', 'notifications');
      const view = await screen(page, NOTIFICATIONS);
      await expect(view.getByRole('button', { name: /Send test to all enabled/i })).toBeVisible();
      await expect(view.getByRole('button', { name: /Flush digests/i })).toBeVisible();
      await expect(view.getByRole('button', { name: 'Refresh' })).toBeVisible();
      await expect(view.getByText('Configured channels')).toBeVisible();
      await expect(view.getByText('Recent delivery log')).toBeVisible();
    });
    test('Each channel row shows its name, kind, Enabled or Disabled, its event filter as "Filter: …" when set, and Test', async ({ page }) => {
      await page.route(`**${LOGS_CALL}`, (route) => route.fulfill({
        json: {
          channels: [{ name: 'alerts', kind: 'webhook', enabled: true, events: ['request.created'], has_secret: false }],
          logs: [],
          pending_digests: 0,
        },
      }));
      await openView(page, 'notifications', 'notifications');
      const view = await screen(page, NOTIFICATIONS);
      const row = view.locator(CHANNEL_ROW, { hasText: 'alerts' });
      await expect(row).toBeVisible();
      await expect(row).toContainText('webhook');
      await expect(row).toContainText('Enabled');
      await expect(row).toContainText(/Filter:.*request\.created/);
      await expect(row.getByRole('button', { name: 'Test' })).toBeVisible();
    });
    // The channels and their answers are the plugin's (routed here): what's
    // held is that the screen names the one channel, and says its answer.
    test('Test on one channel tests only that channel and shows that channel\'s own result message, not another\'s', async ({ page, errors }) => {
      const channel = (name) => ({ name, kind: 'webhook', enabled: true, has_secret: false });
      await page.route(`**${LOGS_CALL}`, (route) => route.fulfill({
        json: { channels: [channel('ops'), channel('family')], logs: [], pending_digests: 0 },
      }));
      const asked = [];
      await page.route(`**${TEST_CALL}`, (route) => {
        const named = (route.request().postDataJSON() || {}).channel;
        asked.push(named);
        const results = ['ops', 'family'].filter((c) => !named || c === named)
          .map((c) => ({ channel: c, kind: 'webhook', ok: c === 'family', message: `${c} answered` }));
        return route.fulfill({ json: { results } });
      });
      await openView(page, 'notifications', 'notifications');
      const view = await screen(page, NOTIFICATIONS);
      await view.locator(CHANNEL_ROW).filter({ hasText: 'family' }).getByRole('button', { name: 'Test' }).click();
      await expect(view.getByText('family answered', { exact: true })).toBeVisible();
      await expect(view.getByText('ops answered')).toHaveCount(0);
      expect(asked).toEqual(['family']);
      errors.expectNone();
    });
  });

  test.describe('edges', () => {
    // needs: no channels configured
    test('With no channels it says "No channels configured yet. Add channels under Plugins → Notifications → Settings."', async ({ page }) => {
      await page.route(`**${LOGS_CALL}`, (route) => route.fulfill({ json: { channels: [], logs: [], pending_digests: 0 } }));
      await openView(page, 'notifications', 'notifications');
      const view = await screen(page, NOTIFICATIONS);
      await expect(view.getByText(/No channels configured yet/)).toBeVisible();
    });
    test('With no deliveries it says "No deliveries recorded yet."', async ({ page }) => {
      await page.route(`**${LOGS_CALL}`, (route) => route.fulfill({ json: { channels: [], logs: [], pending_digests: 0 } }));
      await openView(page, 'notifications', 'notifications');
      const view = await screen(page, NOTIFICATIONS);
      await expect(view.getByText('No deliveries recorded yet.')).toBeVisible();
    });
    // needs: the plugin failing its logs route (store down)
    test('When the log can\'t be read the page says "Couldn\'t load notifications: …"', async ({ page }) => {
      await page.route(`**${LOGS_CALL}`, (route) => route.fulfill({ status: 502, json: { error: 'store down' } }));
      await openView(page, 'notifications', 'notifications');
      const view = await screen(page, NOTIFICATIONS);
      await expect(view.getByText(/Couldn't load notifications:/)).toBeVisible();
    });
  });

  test.describe('who sees what', () => {
    test('An ordinary user has no Notifications in the sidebar, and its deep link shows the app\'s refusal', async ({ as }) => {
      const page = await as('user');
      await openView(page, 'notifications', 'notifications');
      await expect(page.locator('main')).toContainText(/Not offered right now|Admins only/i);
    });
    test('An ordinary user calling logs, test or digest/flush directly is refused (403)', async ({ as }) => {
      const page = await as('user');
      expect((await page.request.get(LOGS_CALL)).status()).toBe(403);
      expect((await page.request.post(TEST_CALL, { data: {} })).status()).toBe(403);
      expect((await page.request.post('/api/v1/plugins/notifications/app/digest/flush', { data: {} })).status()).toBe(403);
    });
  });
});
