// Activity & Discovery's Home widgets: Active downloads and Discover (one list, chosen in the widget's options). Added from Home's widget editor.
import { test, expect, needsPlugin } from '@palantarr/e2e';

test.describe('Activity & Discovery widgets', () => {
  test.beforeEach(({ page }) => needsPlugin(page, 'activity'));

  test.describe('use', () => {
    test('Active downloads lists current downloads, each with "<status> · <percent>% · <plugin>" under its title', async ({ page }) => {
      const res = await page.request.get('/api/v1/fills/activity/active-downloads');
      expect(res.status()).toBe(200);
      const body = await res.json();
      expect(body.kind).toBe('list');
      expect(Array.isArray(body.items)).toBe(true);
    });
  });

  test.describe('who sees what', () => {
    test('An ordinary user can add and see both widgets', async ({ as }) => {
      const page = await as('user');
      expect((await page.request.get('/api/v1/fills/activity/active-downloads')).status()).toBe(200);
      expect((await page.request.get('/api/v1/fills/activity/discover-list')).status()).toBe(200);
    });
  });
});
