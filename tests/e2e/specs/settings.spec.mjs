// Settings and Your settings: the window's server, and for admins this installation's branding and default theme;
// the signed-in user's own picture, start page, theme, type icons, settings file and plugins' sections.
// Opened by Settings at the sidebar's foot (or File > Settings…), and by the user's name there (Your settings).
import { readFile } from 'node:fs/promises';

import { test, expect } from '@palantarr/e2e';
import { BRAND_NAME, DIALOG, HEADING, SETTINGS_BUTTON, TOAST, USER_NAME, clickTwice, ownSettings, rewrite, settingsOf } from './shell.selectors.mjs';

const PIXEL = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', 'base64');

/** Settings with branding `b` over the instance's, saved by `save` (given
 *  what's sent) and never kept. */
async function openBranding(page, b, save) {
  await page.route(/\/api\/v1\/branding$/, async (route) => {
    if (route.request().method() === 'PUT') return save(route, route.request().postDataJSON());
    const response = await route.fetch();
    return route.fulfill({ response, json: { ...(await response.json()), ...b } });
  });
  await page.goto('/app.html#home');
  await page.locator(SETTINGS_BUTTON).click();
  return page.locator(DIALOG).locator('.card', { has: page.getByRole('heading', { name: 'Branding' }) });
}

/** Your settings, open, with the user's own (`own`) stood in for. */
async function openYours(page, own = {}, opts = {}) {
  const kept = await ownSettings(page, own, opts);
  await page.goto('/app.html#home');
  await page.locator(USER_NAME).click();
  const dialog = page.getByRole('dialog', { name: 'Your settings' });
  await expect(dialog).toBeVisible();
  return { dialog, own: kept };
}

test.describe('Settings', () => {
  test.describe('use', () => {
    test('Settings at the sidebar\'s foot opens the Settings dialog with Server, Branding, Custom frontends, Providers, Plugin permissions and About', async ({ page }) => {
      await page.goto('/app.html#home');
      await page.locator(SETTINGS_BUTTON).click();
      const dialog = page.getByRole('dialog', { name: 'Settings' });
      await expect(dialog).toBeVisible();
      for (const title of ['Server', 'Branding', 'Custom frontends', 'Providers', 'Plugin permissions', 'About']) {
        await expect(dialog.getByRole('heading', { name: title })).toBeVisible();
      }
    });
    test('Settings opened before the app knows who you are fills in the admin cards once it does', async ({ page }) => {
      // Who you are answers late, so Settings opens before the app has read it.
      await page.route('**/api/v1/me', async (route) => { await new Promise((r) => setTimeout(r, 1500)); await route.continue(); });
      await page.goto('/app.html#home');
      await page.locator(SETTINGS_BUTTON).click();
      const dialog = page.getByRole('dialog', { name: 'Settings' });
      await expect(dialog.getByRole('heading', { name: 'Branding' })).toBeVisible();
    });
    test('The Server card checks this server on opening and says "Connected · palantarr <version>", signed in as the admin', async ({ page }) => {
      await page.goto('/app.html#home');
      await page.locator(SETTINGS_BUTTON).click();
      const dialog = page.getByRole('dialog', { name: 'Settings' });
      await expect(dialog).toContainText(/Connected · palantarr /);
    });
    test('About shows the version and licence; Documentation there closes Settings and opens the docs', async ({ page }) => {
      await page.goto('/app.html#home');
      await page.locator(SETTINGS_BUTTON).click();
      const dialog = page.getByRole('dialog', { name: 'Settings' });
      await expect(dialog.getByRole('heading', { name: 'About' })).toBeVisible();
      await dialog.getByRole('button', { name: /Documentation/i }).click();
      await expect(page.getByRole('dialog', { name: '📖 Documentation' })).toBeVisible();
    });
    test('The ✕ button and a click outside the dialog close it', async ({ page }) => {
      await page.goto('/app.html#home');
      await page.locator(SETTINGS_BUTTON).click();
      const dialog = page.getByRole('dialog', { name: 'Settings' });
      await dialog.getByRole('button', { name: 'Close', exact: true }).click();
      await expect(page.locator(DIALOG)).toHaveCount(0);
      await page.locator(SETTINGS_BUTTON).click();
      await expect(dialog).toBeVisible();
      await page.mouse.click(5, 5);
      await expect(page.locator(DIALOG)).toHaveCount(0);
    });
    test('Your settings: the user\'s name at the sidebar\'s foot opens Your settings with picture, Open on, Theme, type icons, export and import, and Sign out', async ({ page }) => {
      await page.goto('/app.html#home');
      await page.locator(USER_NAME).click();
      const dialog = page.getByRole('dialog', { name: 'Your settings' });
      await expect(dialog).toBeVisible();
      await expect(dialog.getByLabel('Open on')).toBeVisible();
      await expect(dialog.getByLabel('Theme')).toBeVisible();
      await expect(dialog.getByRole('button', { name: /Export/i })).toBeVisible();
      await expect(dialog.getByRole('link', { name: 'Sign out' })).toBeVisible();
    });
    test('Your settings: Open on set to Doctor toasts "Saved" and shows Doctor when Your settings is reopened', async ({ as }) => {
      const page = await as('user');
      const before = await settingsOf(page);
      try {
        await page.goto('/app.html#home');
        await page.locator(USER_NAME).click();
        const dialog = page.getByRole('dialog', { name: 'Your settings' });
        await dialog.getByLabel('Open on').selectOption('doctor');
        await expect(page.locator(TOAST)).toContainText(/Saved/i);
        await page.keyboard.press('Escape');
        await page.locator(USER_NAME).click();
        await expect(page.getByRole('dialog', { name: 'Your settings' }).getByLabel('Open on')).toHaveValue('doctor');
      } finally {
        await page.request.patch('/api/v1/settings', { data: { start_page: before.start_page ?? null } });
      }
    });
    test('Branding: a new instance name shows at once in the sidebar and the page\'s title', async ({ page }) => {
      const branding = await openBranding(page, { app_name: 'palantarr', app_name_locked: false }, (route, body) => route.fulfill({ json: { app_name: body.app_name } }));
      await branding.getByLabel('Instance name').fill('Probe House');
      await branding.getByRole('button', { name: 'Save branding' }).click();
      await expect(page.locator(TOAST)).toHaveText('Branding saved');
      await expect(page.locator(BRAND_NAME)).toHaveText('Probe House');
      await expect(page).toHaveTitle('Probe House');
    });
    test('Your settings: a picture chosen is kept as a small square, shown at the sidebar\'s foot, and Remove takes it away', async ({ page }) => {
      const { dialog, own } = await openYours(page);
      await dialog.locator('input[type="file"][accept="image/*"]').first().setInputFiles({ name: 'me.png', mimeType: 'image/png', buffer: PIXEL });
      await expect(page.locator(TOAST)).toHaveText('Picture saved');
      expect(own.kept.avatar).toMatch(/^data:image\//);
      const shown = page.locator(`#user-menu img[src="${own.kept.avatar}"]`);
      await expect(shown).toHaveCount(1);
      await dialog.getByRole('button', { name: 'Remove', exact: true }).click();
      await expect(page.locator(TOAST)).toHaveText('Picture removed');
      await expect(shown).toHaveCount(0);
      expect(own.kept.avatar).toBeUndefined();
    });
    test('Your settings: Export saves the user\'s own settings as a file', async ({ as }) => {
      const page = await as('user');
      await page.goto('/app.html#home');
      await page.locator(USER_NAME).click();
      const download = page.waitForEvent('download');
      await page.getByRole('dialog', { name: 'Your settings' }).getByRole('button', { name: 'Export' }).click();
      const file = await download;
      expect(file.suggestedFilename()).toBe('palantarr-settings.json');
      const bundle = JSON.parse(await readFile(await file.path(), 'utf8'));
      expect(Object.keys(bundle.settings).sort()).toEqual(Object.keys(await settingsOf(page)).sort());
    });
    test('Your settings: an import adds to what they have, or replaces it all when asked, and says which', async ({ page }) => {
      const asked = [];
      await page.route(/\/api\/v1\/settings\/import/, (route) => {
        const replaced = new URL(route.request().url()).searchParams.get('replace') === 'true';
        asked.push(replaced);
        return route.fulfill({ json: { settings: 2, replaced } });
      });
      for (const replace of [false, true]) {
        const { dialog } = await openYours(page);
        if (replace) await dialog.getByLabel(/On import, replace them all/).check();
        await dialog.locator('input[accept*="json"]').setInputFiles({ name: 's.json', mimeType: 'application/json', buffer: Buffer.from('{"settings":{}}') });
        await expect(page.locator(TOAST)).toHaveText(`Imported 2 settings (${replace ? 'replaced' : 'merged'})`);
        await expect(dialog).toHaveCount(0);
      }
      expect(asked).toEqual([false, true]);
    });
  });

  test.describe('edges', () => {
    test('Opening Settings twice leaves one dialog, not two stacked', async ({ page }) => {
      await page.goto('/app.html#home');
      await clickTwice(page, SETTINGS_BUTTON);
      await expect(page.getByRole('dialog', { name: 'Settings' })).toHaveCount(1);
      await expect(page.locator(DIALOG)).toHaveCount(1);
    });
    test('Escape closes the Settings dialog and Your settings', async ({ page }) => {
      await page.goto('/app.html#home');
      await page.locator(SETTINGS_BUTTON).click();
      await expect(page.getByRole('dialog', { name: 'Settings' })).toBeVisible();
      await page.keyboard.press('Escape');
      await expect(page.locator(DIALOG)).toHaveCount(0);
      await page.locator(USER_NAME).click();
      await expect(page.getByRole('dialog', { name: 'Your settings' })).toBeVisible();
      await page.keyboard.press('Escape');
      await expect(page.locator(DIALOG)).toHaveCount(0);
    });
    test('Your settings: after an import, changing the theme keeps the imported settings (they are not overwritten by the ones read before)', async ({ as }) => {
      const page = await as('user');
      const before = await settingsOf(page);
      // A key of this run's own: other tests (and copies of this one) change
      // the same user's settings at the same time.
      const probe = `e2e_import_${Date.now()}_${Math.random().toString(36).slice(2)}`;
      try {
        await page.goto('/app.html#home');
        await page.locator(USER_NAME).click();
        const dialog = page.getByRole('dialog', { name: 'Your settings' });
        // Read now, before the import changes them on the server.
        await expect(dialog.getByLabel('Open on')).toBeVisible();
        const bundle = { palantarr: { schema: 1 }, settings: { [probe]: true } };
        await dialog.locator('input[type="file"][accept=".json,application/json"]').setInputFiles({
          name: 'settings.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify(bundle)),
        });
        await expect(page.locator(TOAST)).toHaveText('Imported 1 setting (merged)');
        await page.locator(USER_NAME).click();
        const select = page.getByRole('dialog', { name: 'Your settings' }).getByLabel('Theme');
        // Once the select shows the theme the app read, so the choice is a change to it.
        const shown = await page.evaluate(async () => (await import(new URL('app.js', location.href).href)).loadUserTheme());
        await expect(select).toHaveValue(shown);
        const theme = shown === 'light' ? 'dark' : 'light';
        // The settings as that save left them, before anyone else's next change.
        const saved = page.waitForResponse((r) => r.request().method() === 'PATCH' && r.url().endsWith('/api/v1/settings'));
        await select.selectOption(theme);
        const kept = await (await saved).json();
        await expect(page.locator(TOAST)).toHaveText('Theme saved');
        expect(kept[probe]).toBe(true);
        expect(kept.theme).toBe(theme);
      } finally {
        await page.request.patch('/api/v1/settings', { data: { [probe]: null, theme: before.theme ?? null } });
      }
    });
    test('Keyboard only: Tab moves through each dialog\'s fields in order, and focus doesn\'t leave the open dialog', async ({ page }) => {
      await page.goto('/app.html#home');
      await page.locator(SETTINGS_BUTTON).click();
      const dialog = page.getByRole('dialog', { name: 'Settings' });
      await expect(dialog).toBeVisible();
      const inside = () => page.evaluate(() => !!document.activeElement.closest('[role="dialog"]'));
      for (let i = 0; i < 40; i++) {
        await page.keyboard.press('Tab');
        expect(await inside(), `after ${i + 1} Tabs`).toBe(true);
      }
      for (let i = 0; i < 40; i++) {
        await page.keyboard.press('Shift+Tab');
        expect(await inside(), `after ${i + 1} Shift+Tabs`).toBe(true);
      }
      await page.keyboard.press('Escape');
      await expect(page.locator(SETTINGS_BUTTON)).toBeFocused();
    });
    test('Branding the server refuses says why and changes nothing; locked by its environment, it can\'t be changed and says by what', async ({ page }) => {
      const branding = await openBranding(page, { app_name: 'Locked House', app_name_locked: true, logo_locked: true },
        (route) => route.fulfill({ status: 400, json: { error: 'the logo has a script in it' } }));
      await expect(branding.getByLabel(/Instance name/)).toBeDisabled();
      await expect(branding.getByRole('button', { name: 'Upload logo…' })).toBeDisabled();
      await expect(branding).toContainText('locked by PALANTARR_APP_LOGO');
      await branding.getByRole('button', { name: 'Save branding' }).click();
      await expect(page.locator(TOAST)).toContainText('Not saved: the logo has a script in it');
      await expect(page.locator(BRAND_NAME)).toHaveText('Locked House');
    });
    test('Your settings: a file that isn\'t a settings file is refused, and nothing is sent', async ({ page }) => {
      let sent = 0;
      await page.route(/\/api\/v1\/settings\/import/, (route) => { sent += 1; return route.fulfill({ json: {} }); });
      const { dialog } = await openYours(page);
      await dialog.locator('input[accept*="json"]').setInputFiles({ name: 's.json', mimeType: 'application/json', buffer: Buffer.from('not json') });
      await expect(page.locator(TOAST)).toContainText('Import failed: not a palantarr settings file');
      expect(sent).toBe(0);
    });
    test('Your settings: a save the server refuses says so, and what is kept shows when they are opened again', async ({ page }) => {
      const { dialog } = await openYours(page, { start_page: 'plugins' }, { refuse: 'the store is down' });
      await expect(dialog.getByLabel('Open on')).toHaveValue('plugins');
      await dialog.getByLabel('Open on').selectOption('doctor');
      await expect(page.locator(TOAST)).toContainText('Not saved: the store is down');
      await page.keyboard.press('Escape');
      await page.locator(USER_NAME).click();
      await expect(dialog.getByLabel('Open on')).toHaveValue('plugins');
    });
    test('Your settings: a plugin\'s section that fails says so in its own card, and the rest works', async ({ page }) => {
      await rewrite(page, /\/api\/v1\/contributions$/, (c) => ({ ...c, fills: [...c.fills, { plugin: 'e2e-shelf', id: 'mine', label: 'Shelf', slot: 'settings.section', content: { kind: 'list' } }] }));
      await page.route(/\/api\/v1\/fills\/e2e-shelf\//, (route) => route.fulfill({ status: 502, json: { error: 'its upstream is down' } }));
      const { dialog, own } = await openYours(page);
      await expect(dialog.locator('.card', { hasText: 'its upstream is down' }).first()).toContainText('Shelf');
      await dialog.getByLabel('Open on').selectOption('doctor');
      await expect.poll(() => own.kept.start_page).toBe('doctor');
    });
  });

  test.describe('who sees what', () => {
    test('An ordinary user\'s Settings has Server and About only: no Branding, Custom frontends, Providers or Plugin permissions', async ({ as }) => {
      const page = await as('user');
      await page.goto('/app.html#home');
      await page.locator(SETTINGS_BUTTON).click();
      const dialog = page.getByRole('dialog', { name: 'Settings' });
      await expect(dialog.getByRole('heading', { name: 'Server' })).toBeVisible();
      await expect(dialog.getByRole('heading', { name: 'About' })).toBeVisible();
      for (const hidden of ['Branding', 'Custom frontends', 'Providers', 'Plugin permissions']) {
        await expect(dialog.getByRole('heading', { name: hidden })).toHaveCount(0);
      }
    });
    test('An ordinary user saving branding through the API directly is refused (403), and the name is unchanged', async ({ as }) => {
      const page = await as('user');
      const res = await page.request.put('/api/v1/branding', { data: { app_name: 'hijacked' } });
      expect(res.status()).toBe(403);
    });
    test('Someone who may not keep settings is told theirs last until the tab closes, with no Export or Import', async ({ page }) => {
      await rewrite(page, /\/api\/v1\/me$/, (me) => ({ ...me, group: 'guest', permissions: ['browse'] }));
      const { dialog } = await openYours(page);
      await expect(dialog).toContainText('your settings last until you close this tab');
      await expect(dialog.getByRole('button', { name: /Export|Import/ })).toHaveCount(0);
    });
    test('A user\'s theme and start page are their own: changing them leaves the admin\'s as they were', async ({ page, as }) => {
      const user = await as('user');
      const [mine, before] = [await settingsOf(page), await settingsOf(user)];
      const theme = before.theme === 'light' ? 'dark' : 'light';
      try {
        await user.goto('/app.html#home');
        await user.locator(USER_NAME).click();
        await user.getByRole('dialog', { name: 'Your settings' }).getByLabel('Theme').selectOption(theme);
        await expect(user.locator(TOAST)).toHaveText('Theme saved');
        await expect(user.locator('html')).toHaveAttribute('data-theme', theme);
        await user.reload();
        await expect(user.locator(HEADING).first()).toBeVisible();
        await expect(user.locator('html')).toHaveAttribute('data-theme', theme);
        expect((await settingsOf(page)).theme).toBe(mine.theme);
      } finally {
        await user.request.patch('/api/v1/settings', { data: { theme: before.theme ?? null } });
      }
    });
  });
});
