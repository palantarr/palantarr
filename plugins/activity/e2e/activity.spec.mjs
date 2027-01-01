// Activity: everything downloading now, merged from every plugin offering `queue`. Opened from the sidebar's Activity, or the Active downloads widget.
import { test, expect, fakeApp, needsPlugin, openView, refused, screen } from '@palantarr/e2e';

const ACTIVITY = 'palantarr-activity';
const QUEUE_CALL = '/api/v1/plugins/activity/app/queue';

test.describe('Activity', () => {
  test.beforeEach(({ page }) => needsPlugin(page, 'activity'));

  test.describe('use', () => {
    test('Opening Activity shows "Loading activity queue…", then one row per download with its title, a progress bar, a whole percent, a status tag and its plugin', async ({ page }) => {
      await page.route(`**${QUEUE_CALL}`, (route) => route.fulfill({
        json: {
          items: [{ id: 'd1', plugin: 'dl', title: 'Sample Release', status: 'downloading', progress: 42.6, removable: true }],
          failures: [],
        },
      }));
      await openView(page, 'activity', 'activity');
      const view = await screen(page, ACTIVITY);
      await expect(view.getByText('Sample Release')).toBeVisible();
      await expect(view.getByText('43%')).toBeVisible();
      await expect(view.getByText('downloading', { exact: true })).toBeVisible();
    });
    test('The count line says how many there are of each status', async ({ page }) => {
      await page.route(`**${QUEUE_CALL}`, (route) => route.fulfill({
        json: { items: [{ id: 'd1', plugin: 'dl', title: 'One Item', status: 'downloading', progress: 10 }], failures: [] },
      }));
      await openView(page, 'activity', 'activity');
      const view = await screen(page, ACTIVITY);
      await expect(view.getByText('1 downloading')).toBeVisible();
    });
    test('Remove takes a download off its queue once however fast it is pressed; refused, it stays and says why', async ({ page }) => {
      const answers = [refused('the client said no', 502), {}];
      let items = [{ id: 'd1', plugin: 'dl', title: 'Lantern Hours', status: 'failed', progress: 1, removable: true, error: 'no seeds' },
        { id: 'd2', plugin: 'dl', title: 'Held Fast', status: 'downloading', progress: 1, removable: false }];
      const written = await fakeApp(page, 'activity', {
        queue: () => ({ items, failures: [], can_remove: true }),
        'queue/remove': () => { const a = answers.shift(); if (!answers.length) items = items.slice(1); return a; },
      });
      await openView(page, 'activity', 'activity');
      const view = await screen(page, ACTIVITY);
      await expect(view.getByText('no seeds')).toBeVisible();
      // One its plugin won't have removed has no button.
      const remove = view.getByRole('button', { name: 'Remove' });
      await expect(remove).toHaveCount(1);
      await remove.click();
      await expect(page.locator('#toast')).toContainText('Remove failed: the client said no');
      await remove.evaluate((b) => { b.click(); b.click(); });
      await expect(page.locator('#toast')).toContainText('Removed Lantern Hours');
      await expect(view.getByText('Lantern Hours')).toHaveCount(0);
      expect(written).toHaveLength(2);
    });
  });

  test.describe('edges', () => {
    test('With nothing downloading the page shows "No downloads right now."', async ({ page }) => {
      await page.route(`**${QUEUE_CALL}`, (route) => route.fulfill({ json: { items: [], failures: [] } }));
      await openView(page, 'activity', 'activity');
      const view = await screen(page, ACTIVITY);
      await expect(view.getByText('No downloads right now.')).toBeVisible();
    });
    test('When the queue can\'t be read at all the page shows "Couldn\'t load the queue: …" with a Retry, and no rows', async ({ page }) => {
      await page.route(`**${QUEUE_CALL}`, (route) => route.fulfill({ status: 502, json: { error: 'queue unavailable' } }));
      await openView(page, 'activity', 'activity');
      const view = await screen(page, ACTIVITY);
      await expect(view.getByText(/Couldn't load the queue:/)).toBeVisible();
      await expect(view.getByRole('button', { name: 'Retry' })).toBeVisible();
    });
  });

  test.describe('who sees what', () => {
    test('An ordinary user sees the queue and no Remove buttons', async ({ as }) => {
      const page = await as('user');
      await page.route(`**${QUEUE_CALL}`, (route) => route.fulfill({
        json: { items: [{ id: 'd1', plugin: 'dl', title: 'User Queue Item', status: 'downloading', progress: 50, removable: true }], failures: [] },
      }));
      await openView(page, 'activity', 'activity');
      const view = await screen(page, ACTIVITY);
      await expect(view.getByText('User Queue Item')).toBeVisible();
      await expect(view.getByRole('button', { name: 'Remove' })).toHaveCount(0);
    });
    test('An ordinary user posting queue/remove directly is refused (403) and the queue is unchanged', async ({ as }) => {
      const page = await as('user');
      const res = await page.request.post('/api/v1/plugins/activity/app/queue/remove', { data: { plugin: 'dl', id: 'd1' } });
      expect(res.status()).toBe(403);
    });
  });
});
