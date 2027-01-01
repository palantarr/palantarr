// Sign-in: the stack's login (oauth2-proxy in front, Dex behind it), signing out, and the user menu at the sidebar's foot. Reached by opening the app signed out, or the menu's sign-out.
import { test, expect, USERS, signIn } from '@palantarr/e2e';
import { DIALOG, HEADING, SIDEBAR, TOAST, USER_NAME } from './shell.selectors.mjs';

/** A page of no one's yet, in a context of its own: what it signs into or
 *  out of is nobody else's session. */
const signedOut = async (browser) => (await browser.newContext({ storageState: { cookies: [], origins: [] } })).newPage();

test.describe('Sign-in', () => {
  test.describe('use', () => {
    test('The user menu shows the signed-in user\'s picture (or the generic user icon) and their name, titled "Signed in as <email>: your settings"', async ({ page }) => {
      await page.goto('/app.html#home');
      const name = page.locator(USER_NAME);
      await expect(name).toBeVisible();
      await expect(name).toHaveAttribute('title', `Signed in as ${USERS.admin.email}: your settings`);
      await expect(page.locator('#user-menu img, #user-menu svg').first()).toBeVisible();
    });
    test('Clicking the name in the user menu opens Your settings', async ({ page }) => {
      await page.goto('/app.html#home');
      await page.locator(USER_NAME).click();
      await expect(page.getByRole('dialog', { name: 'Your settings' })).toBeVisible();
    });
    test('Signing in as the user (not an admin) shows no Users link in the sidebar and no admin section views', async ({ as }) => {
      const page = await as('user');
      await page.goto('/app.html#home');
      await expect(page.locator(HEADING).first()).toBeVisible();
      await expect(page.locator(`${SIDEBAR} a[href="#users"]`)).toBeHidden();
      await expect(page.locator(`${SIDEBAR} .nav-section-label`, { hasText: /^Admin$/i })).toHaveCount(0);
    });
    test('/api/v1/me answers the signed-in email (lowercased) as id, signed_in true, and the group\'s permissions', async ({ page }) => {
      const me = await (await page.request.get('/api/v1/me')).json();
      expect(me.id).toBe(USERS.admin.email.toLowerCase());
      expect(me.signed_in).toBe(true);
      expect(Array.isArray(me.permissions)).toBe(true);
      expect(me.permissions).toContain('manage_users');
      expect(me.permissions).toContain('manage_plugins');
    });
    test('Signed out, the page asked for is where signing in lands; signing out ends that session alone, and the next visit asks again', async ({ page, browser }) => {
      const user = await signedOut(browser);
      await user.goto('/app.html#plugins');
      const login = user.locator('input[name="login"]');
      await login.fill(USERS.user.email);
      await user.locator('input[name="password"]').fill(USERS.user.password);
      await user.locator('button[type="submit"]').click();
      await expect(user.locator(HEADING).first()).toHaveText('Plugins');
      await user.locator('#user-menu').getByRole('link', { name: /Sign out/ }).click();
      await expect(login).toBeVisible();
      await user.goto('/app.html');
      await expect(login).toBeVisible();
      expect((await user.request.get('/api/v1/me', { maxRedirects: 0 })).status()).not.toBe(200);
      expect((await (await page.request.get('/api/v1/me')).json()).id).toBe(USERS.admin.email);
      await user.context().close();
    });
  });

  test.describe('edges', () => {
    test('An anonymous request to /api/v1/me, /api/v1/contributions and /api/v1/plugins never answers app data (a redirect to the login or 401)', async ({ playwright, baseURL }) => {
      const anon = await playwright.request.newContext({ baseURL, storageState: { cookies: [], origins: [] } });
      try {
        for (const path of ['/api/v1/me', '/api/v1/contributions', '/api/v1/plugins']) {
          const res = await anon.get(path, { maxRedirects: 0 });
          expect([302, 401, 403], `${path} status`).toContain(res.status());
        }
      } finally {
        await anon.dispose();
      }
    });
    test('An X-Auth-Request-Email header sent by the browser does not change who /api/v1/me says is signed in', async ({ as }) => {
      const page = await as('user');
      const res = await page.request.get('/api/v1/me', { headers: { 'X-Auth-Request-Email': USERS.admin.email } });
      expect((await res.json()).id).toBe(USERS.user.email.toLowerCase());
    });
    test('A dev identity left in localStorage behind the login does not change who the server acts as, and the user menu names the signed-in user, not "DEV <email>"', async ({ page }) => {
      await page.addInitScript((email) => localStorage.setItem('palantarr-dev-owner', email), USERS.user.email);
      await page.goto('/app.html#home');
      const name = page.locator(USER_NAME);
      await expect(name).toHaveAttribute('title', `Signed in as ${USERS.admin.email}: your settings`);
      await expect(name).not.toContainText('DEV');
      expect((await (await page.request.get('/api/v1/me')).json()).id).toBe(USERS.admin.email);
    });
    test('A wrong password signs no one in, and says so on the login form', async ({ browser }) => {
      const page = await signedOut(browser);
      await page.goto('/app.html');
      await page.locator('input[name="login"]').fill(USERS.user.email);
      await page.locator('input[name="password"]').fill('not the password');
      await page.locator('button[type="submit"]').click();
      await expect(page.getByText(/invalid/i)).toBeVisible();
      await expect(page.locator('input[name="password"]')).toBeVisible();
      expect((await page.request.get('/api/v1/me', { maxRedirects: 0 })).status()).not.toBe(200);
      await page.context().close();
    });
    test('A session that ends mid-use says "Signed out" on the next page, not an empty one', async ({ browser }) => {
      const page = await signedOut(browser);
      await signIn(page, 'user');
      await page.context().clearCookies();
      await page.evaluate(() => { location.hash = '#doctor'; });
      await expect(page.locator('main')).toContainText('Signed out: reload to sign in again');
      await page.context().close();
    });
    test('A save after the session ended says they are signed out, and isn\'t said to be kept', async ({ browser }) => {
      const page = await signedOut(browser);
      await signIn(page, 'user');
      await page.locator(USER_NAME).click();
      const theme = page.getByRole('dialog', { name: 'Your settings' }).getByLabel('Theme');
      await expect(theme).toBeVisible();
      await page.context().clearCookies();
      await theme.selectOption((await theme.inputValue()) === 'light' ? 'dark' : 'light');
      await expect(page.locator(TOAST)).toContainText('Not saved: Signed out: reload to sign in again');
    });
    test('No file of the app is served to someone signed out: every path reaches the login', async ({ playwright, baseURL }) => {
      const anon = await playwright.request.newContext({ baseURL, storageState: { cookies: [], origins: [] } });
      try {
        for (const path of ['/', '/app.html', '/frame.html', '/env.js', '/app.js', '/assets/logo.svg']) {
          expect([302, 401, 403], `${path} status`).toContain((await anon.get(path, { maxRedirects: 0 })).status());
        }
      } finally {
        await anon.dispose();
      }
    });
  });

  test.describe('who sees what', () => {
    test('The admin and the user signed in at once in two contexts each see their own name in the user menu and their own Home', async ({ page, as }) => {
      const userPage = await as('user');
      await Promise.all([page.goto('/app.html#home'), userPage.goto('/app.html#home')]);
      await expect(page.locator(USER_NAME)).toHaveAttribute('title', `Signed in as ${USERS.admin.email}: your settings`);
      await expect(userPage.locator(USER_NAME)).toHaveAttribute('title', `Signed in as ${USERS.user.email}: your settings`);
    });
    test('The user\'s /api/v1/me lists only the user group\'s permissions (no manage_plugins, manage_users)', async ({ as }) => {
      const page = await as('user');
      const me = await (await page.request.get('/api/v1/me')).json();
      expect(me.id).toBe(USERS.user.email.toLowerCase());
      expect(me.permissions).not.toContain('manage_plugins');
      expect(me.permissions).not.toContain('manage_users');
    });
    test('In demo mode (?demo=1) no user menu is drawn, whoever is signed in', async ({ page }) => {
      await page.goto('/app.html?demo=1#home');
      await expect(page.locator(HEADING).first()).toBeVisible();
      await expect(page.locator('#user-menu')).toBeHidden();
    });
  });
});
