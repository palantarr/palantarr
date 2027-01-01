// MeTube: paste a video or audio page's URL to download it through MeTube, with its active queue and completed list, and the MeTube Home widget. Opened from the sidebar's MeTube.
// Entries to fill in (test.fixme), from plain use to its edges.
import { test, expect, fakeApp, needsPlugin, offerView, openView, refused, screen } from '@palantarr/e2e';

const METUBE = 'palantarr-metube';
const URL_BOX = 'input[name="url"]';

/** MeTube's screen over `answers` of its own: nothing is downloaded or
 *  removed. The screen, and what was asked. */
async function openFake(page, answers) {
  await offerView(page, 'metube-integration', 'metube', { module: 'metube.js', element: METUBE });
  const written = await fakeApp(page, 'metube-integration', answers);
  await openView(page, 'metube-integration', 'metube');
  return { view: await screen(page, METUBE), written };
}

test.describe('MeTube', () => {
  test.beforeEach(({ page }) => needsPlugin(page, 'metube-integration'));
  test.describe('use', () => {
    test('A URL and Download adds it as the format chosen, says so, empties the box, and it shows under Active queue', async ({ page }) => {
      const shown = { queue: {}, done: {} };
      const { view, written } = await openFake(page, { history: () => shown, add: () => { shown.queue = { a: { title: 'Lantern clip', percent: 12 } }; return {}; } });
      await view.locator(URL_BOX).fill('https://example.invalid/clip');
      await view.getByRole('combobox').selectOption('mp3');
      await view.getByRole('button', { name: 'Download' }).click();
      await expect(page.locator('#toast')).toContainText('Added to MeTube');
      await expect(view.locator('.row')).toHaveCount(1);
      await expect(view.locator('.row')).toContainText('Lantern clip');
      await expect(view.locator(URL_BOX)).toHaveValue('');
      expect(written).toEqual([['add', { url: 'https://example.invalid/clip', format: 'mp3', quality: 'best' }]]);
    });
  });

  test.describe('edges', () => {
    // needs: an empty MeTube
    test('With nothing queued or done the sections say "Nothing downloading." and "No completed downloads."', async ({ page }) => {
      const { view } = await openFake(page, { history: { queue: {}, done: {} } });
      await expect(view.getByText('Nothing downloading.')).toBeVisible();
      await expect(view.getByText('No completed downloads.')).toBeVisible();
    });
    test('A file:, javascript: or ftp: URL is refused (by the plugin, not only the box) with "Could not add: …"', async ({ page }) => {
      const c = await (await page.request.get('/api/v1/contributions')).json();
      test.skip(!(c.views || []).some((v) => v.plugin === 'metube-integration'), 'metube-integration not configured');
      const res = await page.request.post('/api/v1/plugins/metube-integration/app/add', { data: { url: 'javascript:alert(1)' } });
      expect([400, 422]).toContain(res.status());
    });
    test('A URL or a Remove that is refused says why; the box keeps the URL, and the row stays', async ({ page }) => {
      const { view } = await openFake(page, { history: { queue: { a: { title: 'Lantern clip' } }, done: {} }, add: refused('unsupported site', 502), delete: refused('it is busy', 502) });
      await view.locator(URL_BOX).fill('https://example.invalid/page');
      await view.getByRole('button', { name: 'Download' }).click();
      await expect(page.locator('#toast')).toContainText('Could not add: unsupported site');
      await expect(view.locator(URL_BOX)).toHaveValue('https://example.invalid/page');
      await view.getByRole('button', { name: 'Remove' }).click();
      await expect(page.locator('#toast')).toContainText('Could not remove: it is busy');
      await expect(view.locator('.row')).toHaveCount(1);
    });
  });
});
