// TV: Library's premade custom frontend, the library and search in large type, with no sidebar, for a screen across the room and a remote or a pad. Opened by /f/tv (once an admin adds it in Settings → Custom frontends).
import { test, expect, needsPlugin } from '@palantarr/e2e';

/** Adds a copy of the premade TV frontend for `run`, then removes it. */
async function withTv(page, run) {
  const res = await page.request.post('/api/v1/frontends/premade/library/tv', { data: { clone: true } });
  expect(res.status(), await res.text()).toBe(201);
  const { slug, large } = await res.json();
  expect(large).toBe(true);
  try {
    await run(slug);
  } finally {
    await page.request.delete(`/api/v1/frontends/${slug}`);
  }
}

test.describe('TV', () => {
  test.beforeEach(({ page }) => needsPlugin(page, 'library'));

  test('/f/tv shows the library in large type with no sidebar, and arrows reach into it from search', async ({ page }) => {
    await withTv(page, async (slug) => {
      await page.goto(`/app.html#f/${slug}`);
      await expect(page.locator('.portal-brand')).toBeVisible();
      await expect(page.locator('.sidebar')).toBeHidden();
      expect(await page.evaluate(() => Number(getComputedStyle(document.documentElement).zoom))).toBeGreaterThan(1.4);
      await expect(page.locator('.portal-shell .page-body > :not(:empty)').first()).toBeVisible();
      const search = page.locator('.portal-header input[type="search"]');
      await search.focus();
      // Down from search lands on one of the library's own controls.
      await expect.poll(async () => {
        await page.keyboard.press('ArrowDown');
        return page.evaluate(() => document.querySelector('.portal-shell .page-body').contains(document.activeElement));
      }, { timeout: 5000 }).toBe(true);
    });
  });

  test('Leaving the TV frontend for the full app takes the large type with it', async ({ page }) => {
    await withTv(page, async (slug) => {
      await page.goto(`/app.html#f/${slug}`);
      await expect(page.locator('.portal-brand')).toBeVisible();
      await page.getByRole('link', { name: 'Full app' }).click();
      await expect(page.locator('.sidebar')).toBeVisible();
      expect(await page.evaluate(() => document.documentElement.classList.contains('large'))).toBe(false);
    });
  });
});
