// The Requests frontend: Requests' premade custom frontend, tabs Request media and My requests, with no sidebar and no header search. Opened by /f/requests (once an admin adds it in Settings → Custom frontends).
import { test, expect, needsPlugin } from '@palantarr/e2e';

async function withRequestsPortal(page, run) {
  const slug = `req-portal-${Date.now().toString(36)}`;
  const res = await page.request.post('/api/v1/frontends', {
    data: {
      slug,
      name: 'Requests',
      enabled: true,
      public: false,
      allowed_groups: [],
      views: [{ plugin: 'palantarr-requests', view: 'request' }, { plugin: 'palantarr-requests', view: 'mine' }],
      widgets: [],
      allow_search: false,
      hide_sidebar: true,
      branding: null,
    },
  });
  expect(res.status()).toBe(201);
  try {
    await run(slug);
  } finally {
    await page.request.delete(`/api/v1/frontends/${slug}`);
  }
}

test.describe('The Requests frontend', () => {
  test.beforeEach(({ page }) => needsPlugin(page, 'palantarr-requests'));

  test.describe('use', () => {
    // needs: the Requests frontend added, slug requests
    test('/f/requests opens on Request media under the branded header, with no sidebar', async ({ page }) => {
      await withRequestsPortal(page, async (slug) => {
        await page.goto(`/app.html#f/${slug}`);
        await expect(page.locator('.portal-brand')).toBeVisible();
        await expect(page.locator('.sidebar')).toBeHidden();
        await expect(page.getByRole('button', { name: 'Request media' }).or(page.getByRole('link', { name: 'Request media' })).first()).toBeVisible();
        await expect(page.getByRole('button', { name: 'My requests' }).or(page.getByRole('link', { name: 'My requests' })).first()).toBeVisible();
        await expect(page.locator('.portal-search input')).toHaveCount(0);
      });
    });
  });

  test.describe('edges', () => {
    test('/f/nonexistent says there\'s no such frontend, with no uncaught error', async ({ page }) => {
      await page.goto('/app.html#f/nonexistent-portal-xyz');
      await expect(page.locator('main')).toContainText("“nonexistent-portal-xyz” didn't open");
    });
  });
});
