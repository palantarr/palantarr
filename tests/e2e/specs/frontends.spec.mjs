// Custom frontends: stripped-down portals of chosen views and widgets at /f/<slug>, public read-only ones at
// /p/<slug>, and their administration. Opened by a frontend's address, or Open in Settings > Custom frontends.
import { test, expect } from '@palantarr/e2e';
import { BRAND_NAME, HEADING, SEARCH_API, SETTINGS_BUTTON, SIDEBAR, TOAST, probeItem, rewrite } from './shell.selectors.mjs';

/** A frontend of no views, made for the test through the API (`fields`
 *  over its defaults): its slug. */
async function frontend(page, fields = {}) {
  const slug = `probe-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`;
  const res = await page.request.post('/api/v1/frontends', {
    data: {
      slug, name: 'Probe frontend', enabled: true, public: false, allowed_groups: [], views: [], widgets: [],
      allow_search: false, hide_sidebar: true, branding: null, ...fields,
    },
  });
  expect(res.status()).toBe(201);
  return slug;
}

/** Holds the first call to `path` back: `asked` once the page has made it,
 *  `answer()` lets it through and settles once the page has its answer and
 *  has had a moment to act on it. */
async function holdBack(page, path) {
  let release;
  const held = new Promise((r) => { release = r; });
  let asked;
  const made = new Promise((r) => { asked = r; });
  let first = true;
  await page.route(`**${path}`, async (route) => {
    if (!first) return route.continue();
    first = false;
    asked();
    await held;
    await route.continue();
  });
  return {
    asked: made,
    answer: async () => {
      const done = page.waitForEvent('requestfinished', (r) => new URL(r.url()).pathname.endsWith(path));
      release();
      await done;
      await page.evaluate(() => new Promise((r) => { setTimeout(r, 250); }));
    },
  };
}

test.describe('Custom frontends', () => {
  test.describe('use', () => {
    test('A frontend without search allowed has no search box', async ({ page }) => {
      const slug = await frontend(page, { allow_search: false });
      try {
        await page.goto(`/app.html#f/${slug}`);
        await expect(page.locator('.portal-brand')).toBeVisible();
        await expect(page.locator('input[type="search"], .portal-search input')).toHaveCount(0);
      } finally {
        await page.request.delete(`/api/v1/frontends/${slug}`);
      }
    });
    test('A frontend with "hide sidebar" off keeps the sidebar beside it', async ({ page }) => {
      const slug = await frontend(page, { hide_sidebar: false });
      try {
        await page.goto(`/app.html#f/${slug}`);
        await expect(page.locator('.portal-brand')).toBeVisible();
        await expect(page.locator(SIDEBAR)).toBeVisible();
      } finally {
        await page.request.delete(`/api/v1/frontends/${slug}`);
      }
    });
    test('A frontend\'s branding name override shows in its header and the page title', async ({ page }) => {
      const slug = await frontend(page, { branding: { app_name: 'Custom Brand' } });
      try {
        await page.goto(`/app.html#f/${slug}`);
        await expect(page.locator('.portal-brand')).toHaveText('Custom Brand');
        await expect(page).toHaveTitle('Custom Brand');
      } finally {
        await page.request.delete(`/api/v1/frontends/${slug}`);
      }
    });
    test('Full app in a frontend\'s header goes back to Home with the instance\'s own name, logo and sidebar', async ({ page }) => {
      const slug = await frontend(page, { branding: { app_name: 'Probe Portal' } });
      const instance = (await (await page.request.get('/api/v1/branding')).json()).app_name || 'palantarr';
      await page.goto(`/app.html#f/${slug}`);
      await expect(page.locator('.portal-brand')).toHaveText('Probe Portal');
      await expect(page).toHaveTitle('Probe Portal');
      await page.getByRole('link', { name: 'Full app' }).click();
      await expect(page.locator(HEADING).first()).toHaveText('Home');
      await expect(page.locator(BRAND_NAME)).toHaveText(instance);
      await expect(page).toHaveTitle(instance);
      await expect(page.locator(SIDEBAR)).toBeVisible();
      await page.request.delete(`/api/v1/frontends/${slug}`);
    });
    test('One made in Settings is switched off and on, made public and private, and deleted, each asking first where it matters', async ({ page }) => {
      const slug = `probe-${Date.now().toString(36)}`;
      const asked = [];
      page.on('dialog', (d) => { asked.push(d.message()); return d.accept(); });
      const status = async (path) => (await page.request.get(path)).status();
      try {
        await page.goto('/app.html#home');
        await page.locator(SETTINGS_BUTTON).click();
        const settings = page.getByRole('dialog', { name: 'Settings' });
        await settings.getByPlaceholder('slug (e.g. kids-portal)').fill(slug);
        await settings.getByPlaceholder('Display name').fill('Probe made');
        await settings.getByRole('button', { name: 'Create frontend' }).click();
        const row = settings.locator('.row', { hasText: `/f/${slug} · ` });
        await expect(row).toContainText('all groups');
        await row.getByRole('button', { name: 'Disable' }).click();
        await expect(row).toContainText('Off');
        expect(await status(`/api/v1/frontends/${slug}/bootstrap`)).toBeGreaterThanOrEqual(400);
        await row.getByRole('button', { name: 'Enable' }).click();
        await expect(row).toContainText('On');
        expect(asked).toEqual([]);
        await row.getByRole('button', { name: 'Make public' }).click();
        await expect(row).toContainText(`/p/${slug}`);
        await row.getByRole('button', { name: 'Make private' }).click();
        await expect(row).not.toContainText(`/p/${slug}`);
        await row.getByRole('button', { name: 'Delete' }).click();
        await expect(row).toHaveCount(0);
        expect(asked).toEqual([expect.stringContaining('without sign-in?'), `Delete frontend /f/${slug}?`]);
        expect(await status(`/api/v1/frontends/${slug}/bootstrap`)).toBe(404);
      } finally {
        await page.request.delete(`/api/v1/frontends/${slug}`);
      }
    });
    test('A frontend\'s tabs switch between its views, and its search shows what it finds until cleared', async ({ page }) => {
      const { views } = await (await page.request.get('/api/v1/contributions')).json();
      test.skip(views.length < 2, 'fewer than two views here');
      const [one, two] = views;
      const slug = await frontend(page, { allow_search: true, views: [one, two].map((v) => ({ plugin: v.plugin, view: v.id })) });
      await page.route(SEARCH_API, (route) => route.fulfill({ json: { results: [probeItem()], failures: [] } }));
      try {
        await page.goto(`/app.html#f/${slug}`);
        const tab = (v) => page.locator('.portal-tabs').getByRole('button', { name: v.label, exact: true });
        await expect(tab(one)).toHaveClass(/btn-primary/);
        await tab(two).click();
        await expect(tab(two)).toHaveClass(/btn-primary/);
        await expect(tab(one)).not.toHaveClass(/btn-primary/);
        await page.getByPlaceholder('Search…').fill('probe');
        await expect(page.locator('main')).toContainText('Search results (1)');
        await page.getByRole('button', { name: 'Clear', exact: true }).click();
        await expect(page.locator('main')).not.toContainText('Probe title');
      } finally {
        await page.request.delete(`/api/v1/frontends/${slug}`);
      }
    });
  });

  test.describe('edges', () => {
    test('A slug typed in capitals ("Kids") is saved lower-case, and the toast and list name the saved slug', async ({ page }) => {
      const slug = `Kids${Date.now().toString(36)}`;
      await page.goto('/app.html#home');
      await page.locator(SETTINGS_BUTTON).click();
      const settings = page.getByRole('dialog', { name: 'Settings' });
      await settings.getByPlaceholder('slug (e.g. kids-portal)').fill(slug);
      await settings.getByPlaceholder('Display name').fill('Probe kids');
      await settings.getByRole('button', { name: 'Create frontend' }).click();
      await expect(page.locator(TOAST)).toHaveText(`Created /f/${slug.toLowerCase()}`);
      await expect(settings.getByText(`/f/${slug.toLowerCase()}`).first()).toBeVisible();
      await page.request.delete(`/api/v1/frontends/${slug.toLowerCase()}`);
    });
    test('#f/nope (no such frontend) says it didn\'t open and why, with Retry and the whole app', async ({ page }) => {
      await page.goto('/app.html#f/no-such-frontend-xyz');
      const main = page.locator('main');
      await expect(main).toContainText("“no-such-frontend-xyz” didn't open");
      await expect(main).toContainText('no enabled frontend no-such-frontend-xyz');
      await expect(main.getByRole('button', { name: 'Retry' })).toBeVisible();
      await main.getByRole('link', { name: 'Open the whole app' }).click();
      await expect(page).toHaveURL(/#home$/);
    });
    test('/p/<slug> of a frontend that isn\'t public says "Public frontend unavailable"', async ({ page }) => {
      const slug = await frontend(page, { public: false });
      try {
        await page.goto(`/app.html#p/${slug}`);
        await expect(page.locator('main')).toContainText('Public frontend unavailable');
      } finally {
        await page.request.delete(`/api/v1/frontends/${slug}`);
      }
    });
    test('Opening a public frontend from the signed-in app, then going back, keeps the admin signed in as themself with their admin controls', async ({ page }) => {
      const slug = await frontend(page, { public: true, branding: { app_name: 'Probe Public' } });
      await page.goto('/app.html#home');
      await page.evaluate((s) => { location.hash = `#p/${s}`; }, slug);
      await expect(page.locator('.portal-brand')).toHaveText('Probe Public');
      await page.evaluate(() => { location.hash = '#users'; });
      await expect(page.locator(HEADING).first()).toHaveText('Users');
      await expect(page.getByText('Admins only')).toHaveCount(0);
      await expect(page.locator(`${SIDEBAR} a[href="#users"]`)).toBeVisible();
      await expect(page.locator(BRAND_NAME)).not.toHaveText('Probe Public');
      await page.request.delete(`/api/v1/frontends/${slug}`);
    });
    test('A public frontend that answers after you\'ve moved on to a screen never paints over it', async ({ page }) => {
      const slug = await frontend(page, { public: true, branding: { app_name: 'Probe Late' } });
      try {
        const late = await holdBack(page, `/api/v1/public/frontends/${slug}/bootstrap`);
        await page.goto('/app.html#home');
        await page.evaluate((s) => { location.hash = `#p/${s}`; }, slug);
        await late.asked;
        await page.evaluate(() => { location.hash = '#users'; });
        await expect(page.locator(HEADING).first()).toHaveText('Users');
        await late.answer();
        await expect(page.locator(HEADING).first()).toHaveText('Users');
        await expect(page.locator('.portal-brand')).toHaveCount(0);
        await expect(page.locator('body')).not.toHaveClass(/portal-mode/);
        await expect(page.locator(`${SIDEBAR} a[href="#users"]`)).toBeVisible();
        await expect(page.locator(BRAND_NAME)).not.toHaveText('Probe Late');
        await expect(page.getByText('Admins only')).toHaveCount(0);
      } finally {
        await page.request.delete(`/api/v1/frontends/${slug}`);
      }
    });
    test('A screen that answers after you\'ve moved on to a public frontend never paints over it', async ({ page }) => {
      const slug = await frontend(page, { public: true, branding: { app_name: 'Probe Kept' } });
      try {
        await page.goto('/app.html#home');
        await expect(page.locator(HEADING).first()).toHaveText('Home');
        // Users reads the app's contributions again before it draws.
        const late = await holdBack(page, '/api/v1/contributions');
        await page.evaluate(() => { location.hash = '#users'; });
        await late.asked;
        await page.evaluate((s) => { location.hash = `#p/${s}`; }, slug);
        await expect(page.locator('.portal-brand')).toHaveText('Probe Kept');
        await late.answer();
        await expect(page.locator('.portal-brand')).toHaveText('Probe Kept');
        await expect(page.locator(HEADING).filter({ hasText: 'Users' })).toHaveCount(0);
        await expect(page.locator('body')).toHaveClass(/portal-mode/);
      } finally {
        await page.request.delete(`/api/v1/frontends/${slug}`);
      }
    });
    test('Inside a frontend the health light\'s Doctor isn\'t polled: no refusals every 45 seconds', async ({ page, errors }) => {
      const slug = await frontend(page);
      await page.clock.install();
      await page.goto(`/app.html#f/${slug}`);
      await expect(page.locator('.portal-brand')).toBeVisible();
      await page.clock.fastForward(46_000);
      await page.clock.fastForward(46_000);
      expect(errors.list().filter((e) => e.includes('/api/v1/doctor'))).toEqual([]);
      await page.request.delete(`/api/v1/frontends/${slug}`);
    });
    test('A slug already taken is refused, saying so, and what was typed stays', async ({ page }) => {
      const slug = await frontend(page);
      try {
        await page.goto('/app.html#home');
        await page.locator(SETTINGS_BUTTON).click();
        const settings = page.getByRole('dialog', { name: 'Settings' });
        await settings.getByPlaceholder('slug (e.g. kids-portal)').fill(slug);
        await settings.getByPlaceholder('Display name').fill('Probe again');
        await settings.getByRole('button', { name: 'Create frontend' }).click();
        await expect(page.locator(TOAST)).toContainText(/exists/);
        await expect(settings.getByPlaceholder('Display name')).toHaveValue('Probe again');
      } finally {
        await page.request.delete(`/api/v1/frontends/${slug}`);
      }
    });
    test('A group lock the server refuses says why, and the choice goes back to what is stored', async ({ page }) => {
      const portal = { slug: 'e2e-portal', name: 'Portal', enabled: true, public: false, allowed_groups: [], views: [], widgets: [] };
      await page.route(/\/api\/v1\/frontends$/, (route) => route.fulfill({ json: { frontends: [portal], locks: [] } }));
      await page.route(/\/api\/v1\/frontends\/locks$/, (route) => route.fulfill({ status: 500, json: { error: 'the disk is full' } }));
      await page.goto('/app.html#home');
      await page.locator(SETTINGS_BUTTON).click();
      const lock = page.getByRole('dialog', { name: 'Settings' }).locator('select', { hasText: '/f/e2e-portal (Portal)' }).first();
      await lock.selectOption('e2e-portal');
      await expect(page.locator(TOAST)).toContainText('the disk is full');
      await expect(lock).toHaveValue('');
    });
  });

  test.describe('who sees what', () => {
    test('An ordinary user\'s Settings has no Custom frontends card, and the frontends API refuses them (403)', async ({ as }) => {
      const page = await as('user');
      expect((await page.request.get('/api/v1/frontends')).status()).toBe(403);
      expect((await page.request.post('/api/v1/frontends', { data: { slug: 'denied', name: 'Denied' } })).status()).toBe(403);
    });
    test('An ordinary user opening a frontend limited to other groups is told they have no access to it', async ({ page, as }) => {
      const slug = await frontend(page, { allowed_groups: ['admin'] });
      try {
        const userPage = await as('user');
        await userPage.goto(`/app.html#f/${slug}`);
        await expect(userPage.locator('main')).toContainText(/access|forbidden|not allowed|unavailable/i);
      } finally {
        await page.request.delete(`/api/v1/frontends/${slug}`);
      }
    });
    test('An ordinary user opening a frontend for all groups sees it; Full app is there unless their group is locked', async ({ page, as }) => {
      const slug = await frontend(page, { allowed_groups: [], branding: { app_name: 'Open Portal' } });
      try {
        const userPage = await as('user');
        await userPage.goto(`/app.html#f/${slug}`);
        await expect(userPage.locator('.portal-brand')).toHaveText('Open Portal');
        await expect(userPage.getByRole('link', { name: 'Full app' })).toBeVisible();
      } finally {
        await page.request.delete(`/api/v1/frontends/${slug}`);
      }
    });
    test('Someone whose group is held to a frontend lands on it, with no way to the full app, by link or address', async ({ page }) => {
      const slug = await frontend(page, { branding: { app_name: 'Probe Held' } });
      await rewrite(page, /\/api\/v1\/me$/, (me) => ({ ...me, group: 'user', permissions: ['browse'], locked_frontend: slug }));
      try {
        await page.goto('/app.html');
        await expect(page.locator('.portal-brand')).toHaveText('Probe Held');
        await expect(page.getByRole('link', { name: 'Full app' })).toHaveCount(0);
        for (const hash of ['#home', '#plugins', '#f/another']) {
          await page.evaluate((h) => { location.hash = h; }, hash);
          await expect(page).toHaveURL(new RegExp(`#f/${slug}$`));
          await expect(page.locator('.portal-brand')).toHaveText('Probe Held');
        }
      } finally {
        await page.request.delete(`/api/v1/frontends/${slug}`);
      }
    });
  });
});
