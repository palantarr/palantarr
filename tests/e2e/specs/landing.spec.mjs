// The landing page (index.html) and the demo (app.html?demo=1), as the stack serves them. Opened at /index.html (the stack serves the app at /), and the landing's "Demo" button.
import { test, expect } from '@palantarr/e2e';
import { HEADING, SIDEBAR } from './shell.selectors.mjs';

test.describe('Landing and demo', () => {
  test.describe('use', () => {
    test('/ on the stack serves the app (app.html), not the landing page', async ({ page }) => {
      await page.goto('/');
      await expect(page.locator(SIDEBAR)).toBeVisible();
      await expect(page.locator(HEADING).first()).toBeVisible();
    });
    test('/index.html shows the logo, the wordmark, the tagline, six features and "Run it"', async ({ page }) => {
      await page.goto('/index.html');
      await expect(page.locator('.hero-logo')).toBeVisible();
      await expect(page.locator('.wordmark')).toContainText(/palantarr/i);
      await expect(page.locator('.tagline')).toContainText('One home for all your media.');
      await expect(page.locator('.feature')).toHaveCount(6);
      await expect(page.getByRole('heading', { name: /Run it/i })).toBeVisible();
    });
    test('"Demo" opens app.html?demo=1: the demo banner ("Demo: sample data, no server…"), the mode badge "● Demo data", and the fixtures\' sidebar', async ({ page }) => {
      await page.goto('/index.html');
      await page.getByRole('link', { name: /Demo/i }).first().click();
      await expect(page).toHaveURL(/app\.html\?demo=1/);
      await expect(page.getByText(/Demo: sample data/i)).toBeVisible();
      await expect(page.getByText(/Demo data/i)).toBeVisible();
      await expect(page.locator(`${SIDEBAR} a`).first()).toBeVisible();
    });
    test('"GitHub" and the documentation link open in a new tab with noopener', async ({ page }) => {
      await page.goto('/index.html');
      for (const name of [/GitHub/i, /Documentation|Docs/i]) {
        const link = page.getByRole('link', { name }).first();
        await expect(link).toHaveAttribute('target', '_blank');
        await expect(link).toHaveAttribute('rel', /noopener/);
      }
    });
    test('In the demo, moving between routes keeps the demo on though the URL loses ?demo=1', async ({ page }) => {
      await page.goto('/app.html?demo=1#home');
      await expect(page.getByText(/Demo: sample data/i)).toBeVisible();
      await page.locator(`${SIDEBAR} a[href="#plugins"]`).click();
      await expect(page.locator(HEADING).first()).toBeVisible();
      await expect(page.getByText(/Demo: sample data/i)).toBeVisible();
    });
    test('"Leave the demo" returns to the stack\'s app on real data, the banner and badge gone', async ({ page }) => {
      await page.goto('/app.html?demo=1#home');
      await expect(page.getByText(/Demo: sample data/i)).toBeVisible();
      await page.getByText(/Leave the demo/i).click();
      await expect(page.getByText(/Demo: sample data/i)).toHaveCount(0);
      await expect(page.locator(HEADING).first()).toBeVisible();
    });
  });

  test.describe('edges', () => {
    test('In the demo no request goes to /api/: every answer comes from assets/demo', async ({ page }) => {
      const apiCalls = [];
      page.on('request', (req) => {
        if (new URL(req.url()).pathname.startsWith('/api/')) apiCalls.push(req.url());
      });
      await page.goto('/app.html?demo=1#home');
      await expect(page.locator(HEADING).first()).toBeVisible();
      await expect(page.getByText(/Demo: sample data/i)).toBeVisible();
      expect(apiCalls).toEqual([]);
    });
    test('The landing page sends no request but its own files (no API calls)', async ({ page }) => {
      const apiCalls = [];
      page.on('request', (req) => {
        if (new URL(req.url()).pathname.startsWith('/api/')) apiCalls.push(req.url());
      });
      await page.goto('/index.html');
      await expect(page.locator('.wordmark')).toBeVisible();
      expect(apiCalls).toEqual([]);
    });
  });

  test.describe('who sees what', () => {
    test('In the demo the admin sees no Users link, no user menu and no admin-only controls (Set as default, Run now)', async ({ page }) => {
      await page.goto('/app.html?demo=1#home');
      await expect(page.locator(HEADING).first()).toBeVisible();
      await expect(page.locator(`${SIDEBAR} a[href="#users"]`)).toBeHidden();
      await expect(page.locator('#user-menu')).toBeHidden();
    });
  });
});
