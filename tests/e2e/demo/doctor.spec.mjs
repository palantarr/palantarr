// The Doctor's rows, which open to all they say and what resolves it: at a
// phone's width and a desktop's, by a tap, the keyboard and the arrows.
import { test, expect } from '@playwright/test';

const WHOLE = 'What Acme uses these for doesn\'t work until a plugin offers them:\nthing.lookup for widget (Find a widget\'s details): no plugin here offers it\nthing.send (Hand a widget to whoever delivers it, and hear how that went): switched off: Sender';
const CHECKS = [
  { id: 'needs:library', label: 'Library needs', ok: false, severity: 'warning', message: WHOLE, can_fix: false, resolves: [{ at: 'store', capability: 'thing.lookup' }, { at: 'plugin', plugin: 'library' }] },
  { id: 'storage:kept', label: 'Settings kept across restarts', ok: false, severity: 'warning', message: 'No data directory: set PALANTARR_DATA_DIR, or settings are lost on restart', can_fix: false },
  { id: 'storage', label: 'Storage', ok: true, severity: 'critical', message: 'SQLite at /data/palantarr.db', can_fix: false },
];

const RUN = { plugin: 'library', job_id: 'tidy', ok: false, message: 'The shelf can\'t be tidied: its folder isn\'t there any more, and nothing was changed. Put it back, or choose another in the plugin\'s settings.', duration_ms: 5, finished_at: '2027-01-01T00:00:00Z' };
const JOBS = { jobs: [{ plugin: 'library', plugin_name: 'Library', id: 'tidy', label: 'Tidy the shelf', interval_secs: 60, last_run: RUN }], runs: [RUN] };

async function doctor(page) {
  await page.route(/\/assets\/demo\/jobs\.json/, (route) => route.fulfill({ json: JOBS }));
  await page.route(/\/assets\/demo\/doctor\.json/, (route) => route.fulfill({ json: CHECKS }));
  await page.goto('app.html?demo=1#doctor');
  const row = page.locator('main .row', { hasText: 'Library needs' });
  await expect(row).toBeVisible();
  return row;
}

/** Whether all of `node`'s words are drawn: none cut off, nor off the page. */
const whole = (node) => node.evaluate((n) => n.scrollWidth <= n.clientWidth && n.scrollHeight <= n.clientHeight + 1 && n.getBoundingClientRect().right <= innerWidth);

for (const [name, viewport] of Object.entries({ phone: { width: 360, height: 740 }, desktop: { width: 1280, height: 800 } })) {
  test.describe(name, () => {
    test.use({ viewport });

    test('a failing check says it opens, and opened, tells all it has to say with what resolves it', async ({ page }) => {
      const row = await doctor(page);
      const text = row.locator('.row-sub');
      await expect(row.locator('.row-more')).toContainText('More');
      expect(await whole(text), 'cut to its line till then').toBe(false);
      await expect(row.locator('.row-actions')).toBeHidden();

      // Anywhere on it.
      await row.click();
      await expect(row.getByRole('button', { name: 'Library needs' })).toHaveAttribute('aria-expanded', 'true');
      expect(await whole(text)).toBe(true);
      await expect(text).toHaveText(WHOLE, { useInnerText: true });

      // Another opens beside it; its words stay when they're pressed, to be selected.
      const other = page.locator('main .row', { hasText: 'Settings kept' });
      await other.locator('.row-title').click();
      expect(await whole(other.locator('.row-sub'))).toBe(true);
      await expect(other.locator('.row-actions'), 'nothing in the app resolves it').toBeHidden();
      await text.click();
      expect(await whole(text), 'still open').toBe(true);
      await row.locator('.row-title').click();
      await expect(row.locator('.row-actions')).toBeHidden();

      // Checked again, every row is drawn anew, closed.
      await page.getByRole('button', { name: '↻ Re-check' }).click();
      await expect(page.locator('main .row.opening').first()).toBeVisible();
      await expect(page.locator('main .row.open')).toHaveCount(0);
    });

    test('its buttons lead to the plugin, and to the store', async ({ page }) => {
      const row = await doctor(page);
      await row.locator('.row-title').click();
      await row.getByRole('button', { name: 'Open Library' }).click();
      await expect(page.locator('#inspector h2')).toHaveText('Library');
      await page.keyboard.press('Escape');
      await row.getByRole('link', { name: 'Find thing.lookup' }).click();
      await expect(page).toHaveURL(/#plugins\?capability=thing\.lookup/);
      await expect(page.getByRole('combobox', { name: 'Any capability' })).toHaveValue('thing.lookup');
      await expect(page.locator('main')).toContainText('No source lists a plugin offering thing.lookup');
    });

    test('a row opens by the keyboard, and the arrows a remote sends reach its buttons', async ({ page }) => {
      const row = await doctor(page);
      const title = row.getByRole('button', { name: 'Library needs' });
      await title.focus();
      await page.keyboard.press('Enter');
      const first = row.getByRole('link', { name: 'Find thing.lookup' });
      await expect(first).toBeVisible();
      await expect(async () => {
        await page.keyboard.press('ArrowDown');
        expect(await row.evaluate((r) => !!document.activeElement.closest('.row-actions') && r.contains(document.activeElement))).toBe(true);
      }).toPass({ timeout: 3000 });
      await title.focus();
      await page.keyboard.press('Enter');
      await expect(first).toBeHidden();
    });

    test("a job's row, and a run's, open to all the run said", async ({ page }) => {
      await doctor(page);
      for (const name of ['Tidy the shelf', 'Library · tidy']) {
        const row = page.locator('main .row', { has: page.getByRole('button', { name, exact: true }) });
        await expect(row.locator('.row-more')).toContainText('More');
        await row.locator('.row-title').click();
        expect(await whole(row.locator('.row-sub'))).toBe(true);
        await expect(row.locator('.row-sub')).toContainText(RUN.message);
      }
    });
  });
}
