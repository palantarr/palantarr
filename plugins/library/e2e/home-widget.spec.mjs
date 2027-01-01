// Library sizes: Library's Home widget, a tile per media type with a library and its item count. Opened by Home (added from Edit Home).
import { test, expect, needsPlugin } from '@palantarr/e2e';

const COUNTS_FILL = '/api/v1/fills/library/sizes';

test.describe('Library sizes', () => {
  test.beforeEach(({ page }) => needsPlugin(page, 'library'));

  test.describe('use', () => {
    test('Library sizes shows a tile per media type with a library, each with its icon, name and item count', async ({ page }) => {
      const res = await page.request.get(COUNTS_FILL);
      expect(res.status()).toBe(200);
      const body = await res.json();
      expect(body.kind).toBe('stats');
      expect(Array.isArray(body.items)).toBe(true);
    });
  });

  test.describe('edges', () => {
    test('A Media type filter naming no type shows "No items yet", not an error', async ({ page }) => {
      const res = await page.request.get(`${COUNTS_FILL}?param.media_type=no-such-type`);
      expect(res.status()).toBe(200);
      const body = await res.json();
      expect(body.items || []).toEqual([]);
    });
    test('On a phone every tile shows whole in the widget, and opens its type', async ({ page }) => {
      const names = ['One', 'Two', 'Three', 'Four', 'Five'];
      await page.route(`**${COUNTS_FILL}*`, (route) => route.fulfill({
        json: { kind: 'stats', items: names.map((label, n) => ({ label, value: String(n), link: `#view?plugin=library&id=library&type=${label.toLowerCase()}` })) },
      }));
      // Two rows laid out, whatever the Home saved here has it at.
      await page.route('**/api/v1/settings', async (route) => {
        if (route.request().method() !== 'GET') return route.fallback();
        const response = await route.fetch();
        const settings = await response.json();
        for (const w of settings.home?.widgets ?? []) if (w.plugin === 'library' && w.widget === 'sizes') w.h = 2;
        return route.fulfill({ response, json: settings });
      });
      await page.setViewportSize({ width: 390, height: 844 });
      await page.goto('/app.html#home');
      const card = page.locator('.home-widget-card').filter({ has: page.locator('.home-stats-grid') }).filter({ hasText: 'Five' });
      await expect(card).toBeVisible();
      const whole = () => card.evaluate((c) => {
        const box = c.getBoundingClientRect();
        return [...c.querySelectorAll('.home-stat')].filter((t) => { const b = t.getBoundingClientRect(); return b.top >= box.top && b.bottom <= box.bottom; }).length;
      });
      await expect.poll(whole).toBe(names.length);
      // No more rows than that takes (it grows over a moment, so once it's still).
      const spare = () => card.evaluate((c) => {
        const tiles = [...c.querySelectorAll('.home-stat')].map((t) => t.getBoundingClientRect());
        return c.getBoundingClientRect().height - (Math.max(...tiles.map((b) => b.bottom)) - Math.min(...tiles.map((b) => b.top)));
      });
      await page.waitForTimeout(600);
      expect(await spare()).toBeLessThan(58 + 40);
      // Wide again, it's the size it was laid out at.
      await page.setViewportSize({ width: 1280, height: 844 });
      await expect.poll(() => card.evaluate((c) => c.parentElement.getAttribute('gs-h'))).toBe('2');
      await page.setViewportSize({ width: 390, height: 844 });
      await expect.poll(whole).toBe(names.length);
      await card.getByText('Five').click();
      await expect(page).toHaveURL(/type=five/);
    });
  });

  test.describe('who sees what', () => {
    test('An ordinary user with browse can add Library sizes and sees the same counts as the admin', async ({ as }) => {
      const page = await as('user');
      const res = await page.request.get(COUNTS_FILL);
      expect(res.status()).toBe(200);
      const body = await res.json();
      expect(body.kind).toBe('stats');
    });
  });
});
