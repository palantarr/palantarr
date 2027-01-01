// Reports: built-in, plugin and saved reports over the library, calendar and plugins' datasets, with an editor, live preview, CSV, Pin to Home and its Report widget. Opened by the sidebar's Reports, or a Report widget's "Reports ↗".
// Entries to fill in (test.fixme), from plain use to its edges.
import { readFile } from 'node:fs/promises';

import { test, expect, fakeApp, openView, refused, screen } from '@palantarr/e2e';
import { ACTIVE, CARD, CARD_NAME, DIALOG, NAME, PREVIEW, OPEN, REPORTS, RUN_CALL, RUNNING } from './reports.selectors.mjs';

/** Reports, open, its first report's preview drawn. */
async function openReports(page) {
  await openView(page, 'reports', 'reports');
  const reports = await screen(page, REPORTS);
  await expect(reports.locator(OPEN)).toHaveCount(1);
  await expect(reports.locator(PREVIEW)).not.toBeEmpty();
  await expect(reports.locator(PREVIEW)).not.toHaveText(RUNNING);
  return reports;
}

/** A name no other run of these tests has used. */
const unique = (what) => `e2e ${what} ${Date.now()}`;

/** A new report named `name`, saved and open. */
async function saveNew(reports, name) {
  await reports.getByRole('button', { name: '+ New report' }).click();
  await reports.getByPlaceholder(NAME).fill(name);
  await reports.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(reports.locator(CARD, { hasText: name })).toHaveClass(ACTIVE);
}

/** The app's dialog, answered: OK (with `text` typed, for a prompt) or Cancel. */
async function answer(page, ok, text) {
  const dialog = page.getByRole('dialog', DIALOG);
  await expect(dialog).toBeVisible();
  if (text !== undefined) await dialog.getByRole('textbox').fill(text);
  await dialog.getByRole('button', { name: ok ? 'OK' : 'Cancel' }).click();
  await expect(dialog).toHaveCount(0);
}

/** The report named `name` deleted, through its Delete. */
async function remove(page, reports, name) {
  await reports.locator(CARD, { hasText: name }).click();
  await reports.getByRole('button', { name: 'Delete', exact: true }).click();
  await answer(page, true);
  await expect(reports.locator(CARD, { hasText: name })).toHaveCount(0);
}

/** Holds the next run's answer back; the function returned answers it,
 *  later, with a table of `stale` alone. Every other run goes through. */
async function lateRun(page, stale) {
  let held = null;
  await page.route(`**${RUN_CALL}`, (route) => {
    if (held) return route.continue();
    held = route;
    return undefined;
  });
  return () => held.fulfill({ json: { result: { render: 'table', columns: ['title'], rows: [{ title: stale }], series: [] }, failures: [] } });
}

/** Changes the render twice, quickly: the first run answered last, with
 *  `stale`, after the second has been drawn. */
async function twoQuickRuns(page, reports, stale) {
  const late = await lateRun(page, stale);
  await reports.locator('.render-pill', { hasText: 'Table' }).click();
  await page.waitForRequest((r) => r.url().includes(RUN_CALL));
  const second = page.waitForResponse((r) => r.url().includes(RUN_CALL));
  await reports.locator('.render-pill', { hasText: 'List' }).click();
  await second;
  await expect(reports.locator(PREVIEW)).not.toHaveText(RUNNING);
  await late();
  await page.waitForTimeout(1000);
}

/** What CSV downloads: its file name and text. */
/** The CSV a click on CSV saves, once the app asks first (a framed screen's
 *  download waits for the user's OK). */
async function downloaded(page, reports) {
  await reports.getByRole('button', { name: 'CSV' }).click();
  const ok = page.locator('.dc-overlay').getByRole('button', { name: 'OK' });
  const [file] = await Promise.all([page.waitForEvent('download'), ok.click()]);
  return { name: file.suggestedFilename(), text: await readFile(await file.path(), 'utf8') };
}

test.describe('Reports', () => {
  test.describe('use', () => {
    test('Reports lists + New report, Built in with its count, and a section per plugin\'s reports, with the first built-in open', async ({ page }) => {
      const reports = await openReports(page);
      await expect(reports.getByRole('button', { name: '+ New report' })).toBeVisible();
      await expect(reports.getByText(/Built in/i).first()).toBeVisible();
      await expect(reports.locator(OPEN)).toHaveCount(1);
    });
    test('Clicking a report marks it active and shows its editor and preview', async ({ page }) => {
      const reports = await openReports(page);
      const second = reports.locator(CARD).nth(1);
      await second.click();
      await expect(second).toHaveClass(ACTIVE);
      await expect(reports.locator(PREVIEW)).not.toBeEmpty();
    });
    test('+ New report opens a blank bar report, "New report" beside Save', async ({ page }) => {
      const reports = await openReports(page);
      await reports.getByRole('button', { name: '+ New report' }).click();
      await expect(reports.getByPlaceholder(NAME)).toHaveValue('');
      await expect(reports.getByRole('button', { name: 'Save', exact: true })).toBeVisible();
    });
    test('Naming a new report and Save lists it under Yours, opened, with Delete', async ({ page }) => {
      const reports = await openReports(page);
      const name = unique('saved');
      await saveNew(reports, name);
      await expect(reports.getByRole('button', { name: 'Delete', exact: true })).toBeVisible();
      await remove(page, reports, name);
    });
    test('A built-in offers "Save as yours…", which asks a name ("<name> (mine)") and saves a copy under Yours', async ({ page, errors }) => {
      const reports = await openReports(page);
      const builtin = (await reports.locator(OPEN).locator(CARD_NAME).textContent()).trim();
      await reports.getByRole('button', { name: 'Save as yours…' }).click();
      const dialog = page.getByRole('dialog', DIALOG);
      await expect(dialog.getByRole('textbox')).toHaveValue(`${builtin} (mine)`);
      const name = unique('copy');
      await answer(page, true, name);
      await expect(reports.locator(CARD, { hasText: name })).toHaveClass(ACTIVE);
      await remove(page, reports, name);
      errors.expectNone();
    });
    test('Editing a saved report says "Unsaved changes"; saved under another name, it replaces the old one', async ({ page, errors }) => {
      const reports = await openReports(page);
      const name = unique('kept');
      const renamed = unique('renamed');
      await saveNew(reports, name);
      await expect(reports.getByText('Unsaved changes')).toHaveCount(0);
      await reports.getByPlaceholder(NAME).fill(renamed);
      await expect(reports.getByText('Unsaved changes')).toBeVisible();
      await reports.getByRole('button', { name: 'Save', exact: true }).click();
      await expect(reports.locator(CARD, { hasText: renamed })).toHaveClass(ACTIVE);
      await expect(reports.locator(CARD, { hasText: name })).toHaveCount(0);
      await remove(page, reports, renamed);
      errors.expectNone();
    });
    test('Delete asks to confirm, then removes the report from Yours and opens the first built-in', async ({ page, errors }) => {
      const reports = await openReports(page);
      const name = unique('delete');
      await saveNew(reports, name);
      await reports.getByRole('button', { name: 'Delete', exact: true }).click();
      await expect(page.getByRole('dialog', DIALOG)).toContainText(`Delete the report "${name}"?`);
      await answer(page, true);
      await expect(reports.locator(CARD, { hasText: name })).toHaveCount(0);
      await expect(reports.locator(OPEN)).toHaveCount(1);
      await expect(reports.getByRole('button', { name: 'Save as yours…' })).toBeVisible();
      errors.expectNone();
    });
    test('CSV downloads <name>.csv with the preview\'s rows (series, label, value, or the columns)', async ({ page, errors }) => {
      const reports = await openReports(page);
      const name = await reports.getByPlaceholder(NAME).inputValue();
      const csv = await downloaded(page, reports);
      expect(csv.name).toBe(`${name}.csv`);
      expect(csv.text.split('\n')[0]).toMatch(/^"(series","label","value|[^"]+)"/);
      errors.expectNone();
    });
  });

  test.describe('edges', () => {
    test('Changing render or a filter value quickly shows the last change\'s result, never an earlier run arriving late', async ({ page }) => {
      const reports = await openReports(page);
      await twoQuickRuns(page, reports, 'STALE RUN');
      await expect(reports.locator(PREVIEW)).not.toContainText('STALE RUN');
    });
    test('CSV after a quick change downloads what the preview shows', async ({ page }) => {
      const reports = await openReports(page);
      await twoQuickRuns(page, reports, 'STALE RUN');
      expect((await downloaded(page, reports)).text).not.toContain('STALE RUN');
    });
    test('Saving a new report under the name of one already yours asks before replacing it', async ({ page, errors }) => {
      const reports = await openReports(page);
      const name = unique('clash');
      await saveNew(reports, name);
      await reports.getByRole('button', { name: '+ New report' }).click();
      await reports.getByPlaceholder(NAME).fill(name);
      await reports.getByRole('button', { name: 'Save', exact: true }).click();
      await expect(page.getByRole('dialog', DIALOG)).toContainText(`You have a report named "${name}" already. Replace it?`);
      await answer(page, false);
      await expect(reports.locator(CARD, { hasText: name })).toHaveCount(1);
      await reports.getByRole('button', { name: 'Save', exact: true }).click();
      await answer(page, true);
      await expect(reports.locator(CARD, { hasText: name })).toHaveCount(1);
      await expect(reports.locator(CARD, { hasText: name })).toHaveClass(ACTIVE);
      await remove(page, reports, name);
      errors.expectNone();
    });
    test('Cancelling "Save as yours…" saves nothing', async ({ page, errors }) => {
      const reports = await openReports(page);
      const before = await reports.locator(CARD).count();
      await reports.getByRole('button', { name: 'Save as yours…' }).click();
      await answer(page, false);
      await page.waitForTimeout(500);
      expect(await reports.locator(CARD).count()).toBe(before);
      errors.expectNone();
    });
    test('Cancelling Delete keeps the report', async ({ page, errors }) => {
      const reports = await openReports(page);
      const name = unique('kept');
      await saveNew(reports, name);
      await reports.getByRole('button', { name: 'Delete', exact: true }).click();
      await answer(page, false);
      await expect(reports.locator(CARD, { hasText: name })).toHaveClass(ACTIVE);
      await remove(page, reports, name);
      errors.expectNone();
    });
    test('A name of ../../x or with slashes downloads a CSV with a safe file name', async ({ page, errors }) => {
      const reports = await openReports(page);
      await reports.getByRole('button', { name: '+ New report' }).click();
      await reports.getByPlaceholder(NAME).fill('../../x');
      await expect(reports.locator(PREVIEW)).not.toBeEmpty();
      await expect(reports.locator(PREVIEW)).not.toHaveText(RUNNING);
      expect((await downloaded(page, reports)).name).toBe('x.csv');
      errors.expectNone();
    });
    test('Pin to Home on an unsaved report says to save it first, and pins nothing', async ({ page }) => {
      const writes = [];
      page.on('request', (r) => { if (r.method() !== 'GET' && !r.url().includes(RUN_CALL)) writes.push(r.url()); });
      const reports = await openReports(page);
      await reports.getByRole('button', { name: '+ New report' }).click();
      await reports.getByRole('button', { name: 'Pin to Home' }).click();
      await expect(page.locator('#toast')).toContainText('Save this report first, then pin it to Home.');
      expect(writes).toEqual([]);
    });
    test('A report that can\'t run says "Couldn\'t run it: <why>" in the preview', async ({ page }) => {
      await fakeApp(page, 'reports', { run: refused('no such dataset', 422) });
      await openView(page, 'reports', 'reports');
      const reports = await screen(page, REPORTS);
      await expect(reports.locator(PREVIEW)).toContainText("Couldn't run it: no such dataset");
    });
  });
});
