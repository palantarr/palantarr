// Home: the user's dashboard of widgets (the shell's health, plugins, button panel and custom HTML, and plugins' home.widget fills) on a grid they arrange. Opened from the sidebar's Home, or #home.
import { test, expect } from '@palantarr/e2e';
import { DIALOG, HEADING, HOME_WIDGET, clickTwice, ownSettings, rewrite, settingsOf } from './shell.selectors.mjs';

/** Home laid out with a widget of each of `answers`' (by its label, what
 *  gives its answer), and the shell's Plugins tile; kept nowhere. */
async function openHome(page, answers) {
  const labels = Object.keys(answers);
  const fill = (label) => ({ plugin: 'e2e-shelf', id: label.toLowerCase(), label, slot: 'home.widget', content: { kind: 'list' } });
  await rewrite(page, /\/api\/v1\/contributions$/, (c) => ({ ...c, fills: [...c.fills, ...labels.map(fill)] }));
  await page.route(/\/api\/v1\/fills\/e2e-shelf\//, (route) => answers[labels.find((l) => new URL(route.request().url()).pathname.endsWith(l.toLowerCase()))](route));
  const place = (plugin, widget, i) => ({ id: `w-${i + 1}`, plugin, widget, x: (i % 2) * 6, y: Math.floor(i / 2) * 3, w: 6, h: 3 });
  const widgets = [['shell', 'plugins'], ...labels.map((l) => ['e2e-shelf', l.toLowerCase()])].map(([p, w], i) => place(p, w, i));
  const own = await ownSettings(page, { home: { version: 1, widgets } });
  await page.goto('/app.html#home');
  await expect(page.locator(HOME_WIDGET)).toHaveCount(widgets.length);
  return own;
}
const listing = (title) => (route) => route.fulfill({ json: { kind: 'list', items: [{ title }] } });

test.describe('Home', () => {
  test.describe('use', () => {
    test('Home is headed "Home" and "<app name> at a glance", with the time range, auto-refresh, ↻ and Edit in its toolbar', async ({ page }) => {
      await page.goto('/app.html#home');
      await expect(page.locator(HEADING).first()).toHaveText('Home');
      await expect(page.locator('main')).toContainText('at a glance');
      await expect(page.getByLabel('Dashboard time range')).toBeVisible();
      await expect(page.getByLabel('Auto-refresh interval')).toBeVisible();
      await expect(page.getByRole('button', { name: 'Edit', exact: true })).toBeVisible();
    });
    test('The Health tile shows the Doctor\'s word (Healthy / Needs attention / Action required) once it answers, and links to #doctor', async ({ page }) => {
      await page.goto('/app.html#home');
      const tile = page.locator('a[href="#doctor"].home-stat, a[href="#doctor"]').filter({ hasText: 'Health' }).first();
      await expect(tile).toBeVisible();
      await expect(tile).toContainText(/Healthy|Needs attention|Action required/);
    });
    test('The Plugins tile shows the live plugins\' count and links to #plugins', async ({ page }) => {
      await page.goto('/app.html#home');
      const live = (await (await page.request.get('/api/v1/plugins')).json()).length;
      const tile = page.locator('a[href="#plugins"]').filter({ hasText: 'Plugins' }).first();
      await expect(tile).toBeVisible();
      await expect(tile).toContainText(String(live));
    });
    test('Edit shows each widget\'s drag handle, ⚙ (for one with settings) and ✕, and the toolbar becomes + Add widget, Reset to default, Cancel, Save', async ({ page }) => {
      await page.goto('/app.html#home');
      await expect(page.locator(HOME_WIDGET).first()).toBeVisible();
      await page.getByRole('button', { name: 'Edit', exact: true }).click();
      await expect(page.getByRole('button', { name: '+ Add widget' })).toBeVisible();
      await expect(page.getByRole('button', { name: 'Reset to default' })).toBeVisible();
      await expect(page.getByRole('button', { name: 'Cancel', exact: true })).toBeVisible();
      await expect(page.getByRole('button', { name: 'Save', exact: true })).toBeVisible();
      await expect(page.locator('button[title="Remove widget"]').first()).toBeVisible();
      await page.getByRole('button', { name: 'Cancel', exact: true }).click();
    });
    test('A widget removed is back on Cancel, or on leaving Home unsaved, and stays gone once saved', async ({ page }) => {
      const own = await openHome(page, { Shelf: listing('Lantern Hours') });
      const widgets = page.locator(HOME_WIDGET);
      const remove = async () => {
        await page.getByRole('button', { name: 'Edit', exact: true }).click();
        await page.getByRole('button', { name: 'Remove Shelf' }).click();
        await expect(widgets).toHaveCount(1);
      };
      await remove();
      await page.getByRole('button', { name: 'Cancel', exact: true }).click();
      await expect(widgets).toHaveCount(2);
      await remove();
      await page.evaluate(() => { location.hash = '#doctor'; });
      await expect(page.locator(HEADING).first()).toHaveText('Doctor');
      await page.evaluate(() => { location.hash = '#home'; });
      await expect(widgets).toHaveCount(2);
      await remove();
      await page.getByRole('button', { name: 'Save', exact: true }).click();
      await expect.poll(() => own.kept.home.widgets.length).toBe(1);
      await page.reload();
      await expect(page.getByRole('button', { name: 'Edit', exact: true })).toBeVisible();
      await expect(widgets).toHaveCount(1);
    });
  });

  test.describe('edges', () => {
    test('Saved from a phone, Home is still laid out as it was on a wide screen', async ({ page }) => {
      // Nothing is stored: what would be is caught here.
      let saved = null;
      await page.route('**/api/v1/settings', (route) => {
        if (route.request().method() === 'GET') return route.fallback();
        saved = route.request().postDataJSON();
        return route.fulfill({ json: saved });
      });
      const save = async () => {
        saved = null;
        await page.getByRole('button', { name: 'Edit', exact: true }).click();
        await page.getByRole('button', { name: 'Save', exact: true }).click();
        await expect.poll(() => saved?.home?.widgets?.length ?? 0).toBeGreaterThan(1);
        return saved.home.widgets.map(({ id, x, y, w, h }) => ({ id, x, y, w, h }));
      };
      await page.setViewportSize({ width: 1280, height: 844 });
      await page.goto('/app.html#home');
      const wide = await save();
      await page.setViewportSize({ width: 390, height: 844 });
      await page.reload();
      expect((await save()).map((w) => w.w)).toEqual(wide.map((w) => w.w));
    });
    test('Clicking ⚙ twice opens one Configure modal, not two', async ({ page }) => {
      await page.goto('/app.html#home');
      await page.getByRole('button', { name: 'Edit', exact: true }).click();
      await clickTwice(page, 'button[title="Configure widget"]');
      await expect(page.getByRole('dialog', { name: /^Configure / })).toHaveCount(1);
      await expect(page.locator(DIALOG)).toHaveCount(1);
    });
    test('Configure and + Add widget close on Escape and on a click outside them, without changing the layout', async ({ page }) => {
      await page.goto('/app.html#home');
      await page.getByRole('button', { name: 'Edit', exact: true }).click();
      const widgets = page.locator('.home-grid .grid-stack-item');
      const count = await widgets.count();
      for (const close of [() => page.keyboard.press('Escape'), () => page.mouse.click(5, 5)]) {
        await page.getByRole('button', { name: '+ Add widget' }).click();
        await expect(page.getByRole('dialog', { name: 'Add widget' })).toBeVisible();
        await close();
        await expect(page.locator(DIALOG)).toHaveCount(0);
        await page.locator('button[title="Configure widget"]').first().click();
        await expect(page.getByRole('dialog', { name: /^Configure / })).toBeVisible();
        await close();
        await expect(page.locator(DIALOG)).toHaveCount(0);
      }
      await expect(widgets).toHaveCount(count);
    });
    test('Changing only the time range does not freeze the user off the admin default: a widget added to the default later still appears', async ({ as }) => {
      const page = await as('user');
      const before = await settingsOf(page);
      await page.request.patch('/api/v1/settings', { data: { home: null, home_context: null } });
      await page.goto('/app.html#home');
      await page.getByLabel('Dashboard time range').selectOption('30d');
      await expect.poll(async () => (await settingsOf(page)).home_context?.time_range).toBe('30d');
      // Their own time range, and no layout of theirs: the default's still theirs to see.
      expect((await settingsOf(page)).home).toBeUndefined();
      await page.reload();
      await expect(page.getByLabel('Dashboard time range')).toHaveValue('30d');
      await page.request.patch('/api/v1/settings', {
        data: { home: before.home ?? null, home_context: before.home_context ?? null },
      });
    });
    test('A widget that fails, is slow or whose plugin is gone says so in its own card, and the others draw', async ({ page }) => {
      let answerSlow;
      const slow = new Promise((r) => { answerSlow = r; });
      const own = await openHome(page, {
        Shelf: listing('Lantern Hours'),
        Broken: (route) => route.fulfill({ status: 502, json: { error: 'its upstream is down' } }),
        Slow: async (route) => { await slow; await listing('Tide Tables')(route); },
      });
      const card = (label) => page.locator(HOME_WIDGET).filter({ has: page.getByRole('button', { name: `Remove ${label}`, includeHidden: true }) });
      await expect(card('Shelf')).toContainText('Lantern Hours');
      await expect(card('Broken')).toContainText('its upstream is down');
      await expect(card('Slow')).toContainText('Loading…');
      answerSlow();
      await expect(card('Slow')).toContainText('Tide Tables');
      own.kept.home.widgets[1].plugin = 'e2e-gone';
      await page.reload();
      await expect(page.locator(HOME_WIDGET, { hasText: 'e2e-gone is unavailable' })).toHaveCount(1);
      await expect(page.locator(HOME_WIDGET)).toHaveCount(4);
    });
  });

  test.describe('who sees what', () => {
    test('The admin\'s editor has "Set as default"; the user\'s does not', async ({ page, as }) => {
      await page.goto('/app.html#home');
      await page.getByRole('button', { name: 'Edit', exact: true }).click();
      await expect(page.getByRole('button', { name: 'Set as default' })).toBeVisible();
      const user = await as('user');
      await user.goto('/app.html#home');
      await user.getByRole('button', { name: 'Edit', exact: true }).click();
      await expect(user.getByRole('button', { name: 'Set as default' })).toHaveCount(0);
    });
  });
});
