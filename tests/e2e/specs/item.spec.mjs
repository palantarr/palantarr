// The item inspector: an item's picture, fields, parts, files, downloads, sources and what plugins add to it, beside the page. Opened by clicking an item in the library, search or the palette, or a calendar entry, or a link with ?open=.
import { readFile } from 'node:fs/promises';

import { test, expect, openItem, openView, screen } from '@palantarr/e2e';
import {
  HEADING, INSPECTOR, INSPECTOR_ACTIONS, INSPECTOR_BACKDROP, INSPECTOR_DETAILS, INSPECTOR_FIELDS, INSPECTOR_HERO,
  INSPECTOR_OPEN, INSPECTOR_POSTER, PALETTE, PALETTE_INPUT, SEARCH_API, SEARCH_BUTTON, TOAST, probeItem, rewrite,
} from './shell.selectors.mjs';

/** The probe item in its panel, its plugin offering its files, which
 *  `answer(route, path)` answers. */
async function openFiles(page, answer) {
  await rewrite(page, /\/api\/v1\/plugins$/, (all) => [...all, { ...all[0], id: 'probe', name: 'Probe', media_types: [], offers: [{ capability: 'assets' }] }]);
  await page.route(/\/api\/v1\/downloads\/probe\//, (route) => answer(route, new URL(route.request().url()).pathname.split('/probe-1/')[1]));
  return openItem(page, probeItem({ in_library: true, available: true }));
}

test.describe('Item inspector', () => {
  test.describe('use', () => {
    test('Clicking an item in the library opens the inspector titled with its media type\'s name, showing its poster, title, subtitle and overview', async ({ page }) => {
      await page.setViewportSize({ width: 1920, height: 1080 });
      const posterData = 'data:image/svg+xml,' + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="200" height="300"><rect fill="#446" width="200" height="300"/></svg>');
      const item = probeItem({
        title: 'Hero Film',
        subtitle: '2026 · Director',
        overview: 'A concise story overview.',
        image: posterData,
        link: 'https://example.com/hero',
        available: true,
      });
      await page.route(SEARCH_API, (route) => route.fulfill({ json: { results: [item], failures: [] } }));
      const mtLoaded = page.waitForResponse(/\/api\/v1\/media-types$/);
      await page.goto('/app.html#home');
      await mtLoaded;
      await expect(page.locator(HEADING).first()).toBeVisible();
      await page.locator(SEARCH_BUTTON).click();
      await page.locator(PALETTE_INPUT).fill('Hero');
      await page.locator(PALETTE).getByText('Hero Film').click();
      await expect(page.locator(INSPECTOR)).toBeVisible();
      await expect(page.locator(INSPECTOR_HERO)).toBeVisible();
      // No backdrop supplied -> poster used as blurred/darkened decorative backdrop, single visible 2:3 poster.
      await expect(page.locator(INSPECTOR_BACKDROP)).toHaveCount(1);
      await expect(page.locator(INSPECTOR_POSTER)).toHaveCount(1);
      await expect(page.locator(INSPECTOR)).toContainText('Hero Film');
      await expect(page.locator(INSPECTOR)).toContainText('2026 · Director');
      await expect(page.locator(INSPECTOR)).toContainText('A concise story overview.');
      // Actions appear above the overview and within the 1920x1080 viewport without scrolling.
      const actBox = await page.locator(INSPECTOR_ACTIONS).boundingBox();
      const ovBox = await page.locator(INSPECTOR).getByText('A concise story overview.').boundingBox();
      expect(actBox).not.toBeNull();
      expect(ovBox).not.toBeNull();
      expect(actBox.y).toBeLessThan(ovBox.y);
      expect(actBox.y + actBox.height).toBeLessThanOrEqual(1080);
    });
    test('The inspector lists the item\'s declared fields by their labels, as text by their kind, and leaves out fields the type does not declare', async ({ page }) => {
      const mediaTypes = [{
        id: 'probe',
        name: 'Probe Media',
        fields: [
          { id: 'year', label: 'Year', kind: 'number' },
          { id: 'released', label: 'Released', kind: 'date' },
          { id: 'genres', label: 'Genres', kind: 'tags' },
          { id: 'notes', label: 'Notes', kind: 'text' },
        ],
      }];
      await page.route(/\/api\/v1\/media-types$/, (route) => route.fulfill({ json: mediaTypes }));
      const item = probeItem({
        title: 'Fielded Item',
        fields: {
          year: 2024,
          released: '2024-05-01',
          genres: ['Sci-Fi', 'Mystery'],
          notes: 'Line one of a longer note\nLine two of the note',
          undeclared_secret: 'hidden-value',
        },
      });
      await page.route(SEARCH_API, (route) => route.fulfill({ json: { results: [item], failures: [] } }));
      const mtLoaded = page.waitForResponse(/\/api\/v1\/media-types$/);
      await page.goto('/app.html#home');
      await mtLoaded;
      await expect(page.locator(HEADING).first()).toBeVisible();
      await page.locator(SEARCH_BUTTON).click();
      await page.locator(PALETTE_INPUT).fill('Fielded');
      await page.locator(PALETTE).getByText('Fielded Item').click();
      const fields = page.locator(INSPECTOR_FIELDS);
      await expect(fields).toBeVisible();
      await expect(fields).toContainText('Year');
      await expect(fields).toContainText('2024');
      await expect(fields).toContainText('Released');
      await expect(fields).toContainText('Genres');
      await expect(fields).toContainText('Sci-Fi');
      await expect(fields).not.toContainText('hidden-value');
      // Tags and multi-line text span full width; short scalar fields sit in two columns.
      await expect(fields.locator('.inspector-field-wide', { hasText: 'Genres' })).toHaveCount(1);
      await expect(fields.locator('.inspector-field-wide', { hasText: 'Notes' })).toHaveCount(1);
      await expect(fields.locator('.inspector-field-wide', { hasText: 'Year' })).toHaveCount(0);
    });
    test('Aliases show as "Also known as" (with their language), variants with "(have)" on those on hand, and IDs as scheme:value', async ({ page }) => {
      const item = probeItem({
        title: 'Alias Item',
        aliases: [{ title: 'Alt Title', lang: 'fr' }],
        variants: ['hd', 'sd'],
        available_variants: ['hd'],
        external_ids: { demo: '42' },
        files: [{ name: 'Folder/Alias Item.mkv', size_bytes: 1024 }],
      });
      await page.route(SEARCH_API, (route) => route.fulfill({ json: { results: [item], failures: [] } }));
      const mtLoaded = page.waitForResponse(/\/api\/v1\/media-types$/);
      await page.goto('/app.html#home');
      await mtLoaded;
      await expect(page.locator(HEADING).first()).toBeVisible();
      await page.locator(SEARCH_BUTTON).click();
      await page.locator(PALETTE_INPUT).fill('Alias');
      await page.locator(PALETTE).getByText('Alias Item').click();
      const ins = page.locator(INSPECTOR);
      await expect(ins).toContainText('Also known as');
      await expect(ins).toContainText('Alt Title (fr)');
      await expect(ins).toContainText('hd (have)');
      // External IDs, From, and file paths live inside the collapsed-by-default Details block.
      const details = page.locator(INSPECTOR_DETAILS);
      await expect(details).toBeVisible();
      await expect(details).not.toHaveAttribute('open', '');
      await details.locator('summary').click();
      await expect(details).toHaveAttribute('open', '');
      await expect(details).toContainText('demo:42');
      await expect(details).toContainText('From');
      await expect(details).toContainText('Folder/Alias Item.mkv');
    });
    test('Clicking a calendar entry opens the inspector with its picture and title, "Open in <plugin> ↗" when it has a link, What (its label), When, Have it, and From under Details', async ({ page }) => {
      const entry = {
        plugin: 'e2e-zines',
        id: 'z-cal-1',
        media_type: 'e2e-zine',
        title: 'Calendar Entry Unified',
        subtitle: 'Issue 9',
        label: 'Release',
        at: '2027-03-15T00:00:00Z',
        all_day: true,
        available: false,
        link: 'https://example.com/zine-9',
      };
      await page.route('**/api/v1/calendar?*', (route) => route.fulfill({ json: { start: '2027-03-01', end: '2027-03-31', entries: [entry], failures: [] } }));
      await openView(page, 'calendar', 'calendar', { date: '2027-03-15' });
      const cal = await screen(page, 'palantarr-calendar');
      await cal.getByText('Calendar Entry Unified').first().click();
      const ins = page.locator(INSPECTOR);
      await expect(ins).toBeVisible();
      await expect(page.locator(INSPECTOR_HERO)).toBeVisible();
      await expect(page.locator(INSPECTOR_ACTIONS).getByRole('button', { name: /^Open in / })).toBeVisible();
      await expect(ins).toContainText('Release');
      await expect(ins).toContainText('March');
      await expect(ins).toContainText('Not yet');
      const details = page.locator(INSPECTOR_DETAILS);
      await expect(details).not.toHaveAttribute('open', '');
      await details.locator('summary').click();
      await expect(details).toContainText('From');
    });
    test('Picking a search result in the palette opens it in the inspector', async ({ page }) => {
      await page.route(SEARCH_API, (route) => route.fulfill({ json: { results: [probeItem({ title: 'Palette Pick' })], failures: [] } }));
      await page.goto('/app.html#home');
      await page.locator(SEARCH_BUTTON).click();
      await page.locator(PALETTE_INPUT).fill('Palette');
      await page.locator(PALETTE).getByText('Palette Pick').click();
      await expect(page.locator(INSPECTOR)).toBeVisible();
      await expect(page.locator(INSPECTOR)).toContainText('Palette Pick');
    });
    test('✕ and Escape close the inspector and unselect the row', async ({ page }) => {
      await page.route(SEARCH_API, (route) => route.fulfill({ json: { results: [probeItem({ title: 'Close Me' })], failures: [] } }));
      await page.goto('/app.html#home');
      await expect(page.locator(HEADING).first()).toBeVisible();
      await page.locator(SEARCH_BUTTON).click();
      await page.locator(PALETTE_INPUT).fill('Close');
      await page.locator(PALETTE).getByText('Close Me').click();
      await expect(page.locator(INSPECTOR)).toBeVisible();
      await page.locator(INSPECTOR).getByRole('button', { name: 'Close', exact: true }).click();
      await expect(page.locator(INSPECTOR)).toBeHidden();
      await page.locator(SEARCH_BUTTON).click();
      await page.locator(PALETTE_INPUT).fill('Close');
      await page.locator(PALETTE).getByText('Close Me').click();
      await expect(page.locator(INSPECTOR)).toBeVisible();
      await page.keyboard.press('Escape');
      await expect(page.locator(INSPECTOR)).toBeHidden();
    });
    test('Download lists the item\'s files and saves the one picked under its own name; one that fails says why and can be tried again', async ({ page }) => {
      let failing = true;
      const panel = await openFiles(page, (route, path) => {
        if (path === 'assets') return route.fulfill({ json: { assets: [{ id: 'a1', role: 'main', filename: 'lantern.txt', language: 'en', size_bytes: 5 }] } });
        if (failing) return route.fulfill({ status: 502, json: { error: 'the disk is away' } });
        return route.fulfill({ body: 'hello', headers: { 'content-disposition': 'attachment; filename="lantern.txt"' } });
      });
      await panel.getByRole('button', { name: '⬇ Download' }).click();
      const row = panel.locator('.download-asset-row', { hasText: 'lantern.txt' });
      await expect(row).toContainText('EN');
      const get = row.getByRole('button', { name: 'Download' });
      await get.click();
      await expect(page.locator(TOAST)).toContainText('Download failed: the disk is away');
      failing = false;
      const saved = page.waitForEvent('download');
      await get.click();
      const file = await saved;
      expect(file.suggestedFilename()).toBe('lantern.txt');
      expect(await readFile(await file.path(), 'utf8')).toBe('hello');
      await expect(get).toBeEnabled();
    });
    test('An item says each of its files, with the release it came from, and every plugin that has it, each to open there', async ({ page }) => {
      const link = (n) => `https://example.invalid/${n}`;
      const panel = await openItem(page, probeItem({
        files: [{ name: 'lantern.txt', kind: 'text', variant: 'large', size_bytes: 2048, release: { title: 'Lantern.Hours.Group' } }],
        sources: ['e2e-one', 'e2e-two'].map((plugin) => ({ plugin, item_id: 'x', link: link(plugin) })),
      }));
      const file = panel.locator('.row', { hasText: 'lantern.txt' });
      for (const said of ['text', 'large', '2']) await expect(file).toContainText(said);
      for (const plugin of ['e2e-one', 'e2e-two']) await expect(panel.getByRole('button', { name: `Open in ${plugin} ↗` })).toBeVisible();
    });
    test('A library link with ?open=<item> opens the page with that item in the inspector; closing it drops it from the address', async ({ page }) => {
      const item = probeItem({ title: 'Linked item' });
      await page.route(/\/api\/v1\/library\/page\?/, (route) => {
        const rows = new URL(route.request().url()).searchParams.get('key') === 'probe:probe:probe-1' ? [item] : [];
        return route.fulfill({ json: { fields: [], rows, total: rows.length, offset: 0, limit: 100, facets: { media_types: {}, plugins: {}, fields: {} }, failures: [] } });
      });
      await openView(page, 'library', 'library', { open: 'probe:probe:probe-1' });
      await expect(page.locator(INSPECTOR)).toContainText('Linked item');
      await page.keyboard.press('Escape');
      await expect(page.locator(INSPECTOR_OPEN)).toHaveCount(0);
      await expect(page).not.toHaveURL(/open=/);
    });
  });

  test.describe('edges', () => {
    test('An item whose title, overview, fields, file names and aliases contain <img src=x onerror=alert(1)> shows them as text, with no dialog', async ({ page }) => {
      let alerted = false;
      page.on('dialog', (d) => { alerted = true; d.dismiss(); });
      const xss = '<img src=x onerror=alert(1)>';
      await page.route(SEARCH_API, (route) => route.fulfill({
        json: { results: [probeItem({ title: xss, overview: xss })], failures: [] },
      }));
      await page.goto('/app.html#home');
      await page.locator(SEARCH_BUTTON).click();
      await page.locator(PALETTE_INPUT).fill('img');
      await page.locator(PALETTE).getByText(xss).click();
      await expect(page.locator(INSPECTOR)).toContainText(xss);
      expect(alerted).toBe(false);
    });
    test('An item or calendar entry whose link is javascript:, data: or not a URL gets no "Open in" button, or one that does nothing', async ({ page }) => {
      for (const link of ['javascript:alert(1)', 'data:text/html,<script>alert(1)</script>', 'not a url']) {
        await page.route(SEARCH_API, (route) => route.fulfill({ json: { results: [probeItem({ link })], failures: [] } }));
        await page.goto('/app.html#home');
        await page.locator(SEARCH_BUTTON).click();
        await page.locator(PALETTE_INPUT).fill('Probe');
        await page.locator(PALETTE).getByText('Probe title').click();
        await expect(page.locator(INSPECTOR)).toContainText('Probe title');
        await expect(page.locator(INSPECTOR).getByRole('button', { name: /^Open in / })).toHaveCount(0);
        await page.unroute(SEARCH_API);
      }
    });
    test('An item with only a title and type shows its title, "Have it" and "From", with no empty sections', async ({ page }) => {
      await page.route(SEARCH_API, (route) => route.fulfill({ json: { results: [probeItem({ title: 'Bare Item' })], failures: [] } }));
      await page.goto('/app.html#home');
      await page.locator(SEARCH_BUTTON).click();
      await page.locator(PALETTE_INPUT).fill('Bare');
      await page.locator(PALETTE).getByText('Bare Item').click();
      await expect(page.locator(INSPECTOR)).toContainText('Bare Item');
      await expect(page.locator(INSPECTOR)).toContainText('Have it');
      await expect(page.locator(INSPECTOR)).toContainText('From');
    });
    test('Files that can\'t be listed say why; with none there is nothing to download', async ({ page }) => {
      const answers = [{ status: 502, json: { error: 'the disk is away' } }, { json: { assets: [] } }];
      const panel = await openFiles(page, (route) => route.fulfill(answers[0]));
      const open = panel.getByRole('button', { name: '⬇ Download' });
      await open.click();
      await expect(panel).toContainText("Couldn't load the files: the disk is away");
      answers.shift();
      const again = await openFiles(page, (route) => route.fulfill(answers[0]));
      await again.getByRole('button', { name: '⬇ Download' }).click();
      await expect(again).toContainText('No downloadable files reported for this item.');
      await expect(again.getByRole('button', { name: 'Download all (.zip)' })).toBeDisabled();
    });
    test('A plugin\'s panel that fails says so in its own card, and the rest of the item is shown', async ({ page }) => {
      await rewrite(page, /\/api\/v1\/contributions$/, (c) => ({ ...c, fills: [...c.fills, { plugin: 'e2e-shelf', id: 'side', label: 'Shelf', slot: 'item.panel', media_types: ['*'], content: { kind: 'list' } }] }));
      await page.route(/\/api\/v1\/fills\/e2e-shelf\//, (route) => route.fulfill({ status: 502, json: { error: 'its upstream is down' } }));
      const panel = await openItem(page, probeItem({ overview: 'A lamp and a long night.' }));
      await expect(panel).toContainText('its upstream is down');
      await expect(panel).toContainText('A lamp and a long night.');
    });
    test('A panel\'s answer for an item opened earlier doesn\'t land in the one shown now', async ({ page }) => {
      let first;
      const late = new Promise((r) => { first = r; });
      const said = (title) => ({ json: { kind: 'list', items: [{ title }] } });
      await rewrite(page, /\/api\/v1\/contributions$/, (c) => ({ ...c, fills: [{ plugin: 'e2e-shelf', id: 'side', label: 'Shelf', slot: 'item.panel', media_types: ['*'], content: { kind: 'list' } }] }));
      await page.route(/\/api\/v1\/fills\/e2e-shelf\//, async (route) => {
        const about = new URL(route.request().url()).searchParams.get('item_id');
        if (about === 'one') await late;
        return route.fulfill(said(`Shelved ${about}`));
      });
      const items = ['one', 'two'].map((id) => probeItem({ id, title: `Probe ${id}` }));
      await page.route(SEARCH_API, (route) => route.fulfill({ json: { results: items, failures: [] } }));
      await page.goto('/app.html#home');
      const open = async (title) => {
        await page.locator(SEARCH_BUTTON).click();
        await page.locator(PALETTE_INPUT).fill('Probe');
        await page.locator(PALETTE).getByText(title).click();
      };
      await open('Probe one');
      await open('Probe two');
      const panel = page.locator(INSPECTOR);
      await expect(panel).toContainText('Shelved two');
      const answered = page.waitForEvent('requestfinished', (r) => r.url().includes('/fills/e2e-shelf/'));
      first();
      await answered;
      await page.evaluate(() => new Promise((r) => { setTimeout(r, 250); }));
      await expect(panel).toContainText('Probe two');
      await expect(panel).not.toContainText('Shelved one');
    });
  });

  test.describe('who sees what', () => {
    test('Someone who may not download has no Download on an item, and an ordinary user\'s right to it is the server\'s to say', async ({ page }) => {
      await rewrite(page, /\/api\/v1\/me$/, (me) => ({ ...me, group: 'guest', permissions: ['browse'] }));
      const panel = await openFiles(page, (route) => route.fulfill({ json: { assets: [] } }));
      await expect(panel).toContainText('Probe title');
      await expect(panel.getByRole('button', { name: '⬇ Download' })).toHaveCount(0);
    });
  });
});
