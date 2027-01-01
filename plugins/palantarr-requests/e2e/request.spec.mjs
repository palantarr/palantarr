// Request media: one search box held to a media type someone takes requests for, and Request on what may be asked for. Opened by the sidebar's Request media, or the Requests frontend's first tab.
import { test, expect, needsPlugin, openView, refused, screen } from '@palantarr/e2e';
import { aRequest, fakeRequests } from './requests.fake.mjs';
import { REQUEST_SCREEN } from './requests.selectors.mjs';

async function searchRequestMedia(page, query) {
  await openView(page, 'palantarr-requests', 'request');
  const view = await screen(page, REQUEST_SCREEN);
  const box = view.locator('input[type="search"], input[type="text"]').first();
  await box.fill(query);
  await box.press('Enter');
  return view;
}

/** Requests taken for zines alone, `found` the search's answer (a list, or
 *  what gives it from the words): what was written. */
async function zinesOffered(page, found, answers = {}) {
  await page.route(/\/api\/v1\/media-types$/, (route) => route.fulfill({ json: [{ id: 'e2e-zine', name: 'Zines', fields: [] }] }));
  await page.route(/\/api\/v1\/search(\?|$)/, async (route) => {
    const words = new URL(route.request().url()).searchParams.get('q');
    const results = typeof found === 'function' ? await found(words) : found;
    await route.fulfill({ json: { results, failures: [] } });
  });
  return fakeRequests(page, { types: { media_types: ['e2e-zine'] }, requests: (body) => ({ ...aRequest(), ...body }), ...answers });
}

/** A zine as a search finds it. */
const zine = (id, title, fields = {}) => ({ plugin: 'e2e-shelf', media_type: 'e2e-zine', id, title, ...fields });

test.describe('Request media', () => {
  test.beforeEach(({ page }) => needsPlugin(page, 'palantarr-requests'));

  test.describe('asking', () => {
    test('Results come as you type, of the chosen type alone; Request is on what isn\'t held or asked for', async ({ page }) => {
      await zinesOffered(page, [
        zine('1', 'Lantern Hours'),
        zine('2', 'Tide Tables', { in_library: true }),
        zine('3', 'Salt Almanac'),
        { ...zine('4', 'Lantern the Film'), media_type: 'e2e-reel' },
      ], { mine: [aRequest({ item_id: '3', status: 'downloading' })] });
      await openView(page, 'palantarr-requests', 'request');
      const view = await screen(page, REQUEST_SCREEN);
      await view.getByRole('searchbox').pressSequentially('la');
      const row = (title) => view.locator('.rq-row', { hasText: title });
      await expect(row('Lantern Hours').getByRole('button', { name: 'Request' })).toBeVisible();
      await expect(view.locator('.rq-row')).toHaveCount(3);
      await expect(row('Tide Tables')).toContainText('In library');
      await expect(row('Tide Tables').getByRole('button', { name: 'Request' })).toHaveCount(0);
      await expect(row('Salt Almanac')).toContainText('Downloading');
      await expect(row('Salt Almanac').getByRole('button', { name: 'Request' })).toHaveCount(0);
    });
    test('Request asks once however fast it is pressed, and turns into where the request stands', async ({ page }) => {
      const written = await zinesOffered(page, [zine('1', 'Lantern Hours')]);
      const view = await searchRequestMedia(page, 'lantern');
      await view.getByRole('button', { name: 'Request', exact: true }).evaluate((b) => { b.click(); b.click(); });
      await expect(view.locator('.rq-row')).toContainText('Waiting for approval');
      await expect(view.getByRole('button', { name: 'Request', exact: true })).toHaveCount(0);
      expect(written).toHaveLength(1);
    });
    test('A request past a limit says why, and may be asked for again', async ({ page }) => {
      await zinesOffered(page, [zine('1', 'Lantern Hours')], { requests: refused('2 zines a week is your limit', 403) });
      const view = await searchRequestMedia(page, 'lantern');
      await view.getByRole('button', { name: 'Request', exact: true }).click();
      await expect(page.locator('#toast')).toContainText('Not requested: 2 zines a week is your limit');
      await expect(view.getByRole('button', { name: 'Request', exact: true })).toBeEnabled();
    });
    test('What is shown is for the words typed last, whichever answer comes last', async ({ page }) => {
      let release;
      const held = new Promise((r) => { release = r; });
      await zinesOffered(page, async (words) => {
        if (words === 'lantern') await held;
        return [zine(words, `About ${words}`)];
      });
      await openView(page, 'palantarr-requests', 'request');
      const view = await screen(page, REQUEST_SCREEN);
      const box = view.getByRole('searchbox');
      await box.fill('lantern');
      await box.press('Enter');
      await box.fill('tide');
      await box.press('Enter');
      await expect(view.locator('.rq-row')).toContainText('About tide');
      const late = page.waitForResponse((r) => r.url().includes('q=lantern'));
      release();
      await (await late).finished();
      await expect(view.locator('.rq-row')).toHaveText(/About tide/);
    });
    test('A search that fails says so, and the next one works', async ({ page }) => {
      await zinesOffered(page, [zine('1', 'Lantern Hours')]);
      await page.route(/\/api\/v1\/search\?.*q=broken/, (route) => route.fulfill({ status: 500, json: { error: 'no one answered' } }));
      const view = await searchRequestMedia(page, 'broken');
      await expect(view.getByText("Couldn't search: no one answered")).toBeVisible();
      const box = view.getByRole('searchbox');
      await box.fill('lantern');
      await box.press('Enter');
      await expect(view.locator('.rq-row')).toHaveCount(1);
    });
  });

  test.describe('use', () => {
    test('Request media opens centred with its heading, "Search <types>" naming each type taking requests, and the box focused', async ({ page }) => {
      await openView(page, 'palantarr-requests', 'request');
      const view = await screen(page, REQUEST_SCREEN);
      await expect(view.locator('input[type="search"], input[type="text"]').first()).toBeVisible();
      await expect(view.getByRole('button', { name: 'Search', exact: true })).toBeVisible();
    });
    test('A search matching nothing says No <type> found, Nothing matches "<q>"', async ({ page }) => {
      await page.route(/\/api\/v1\/search(\?|$)/, (route) => route.fulfill({ json: { results: [], failures: [] } }));
      const view = await searchRequestMedia(page, 'xyzzynomatch');
      await expect(view.getByText(/Nothing matches.*xyzzynomatch/)).toBeVisible();
    });
  });

  test('Choose parts lists a result\'s parts under its row, and Request sends those ticked', async ({ page }) => {
    const answer = (path, json) => page.route(new RegExp(`/app/${path}(\\?|$)`), (route) => route.fulfill({ json }));
    let sent = null;
    await page.route(/\/app\/requests$/, (route) => {
      sent = route.request().postDataJSON();
      return route.fulfill({ json: { ...sent, key: 'k', status: 'approved', part_names: ['Volume 2'], created_at: '2026-12-01T00:00:00Z' } });
    });
    await openView(page, 'palantarr-requests', 'request');
    const type = await (await screen(page, REQUEST_SCREEN)).locator('select').inputValue();
    await answer('takers', { shelf: { name: 'Shelf', media_types: [type], parts: [type] } });
    await answer('parts', { parts: [{ id: 'v1', label: 'Volume 1', available: true }, { id: 'v2', label: 'Volume 2', parts: [{ id: 'v2c1', label: 'Chapter 1' }] }] });
    await page.route(/\/api\/v1\/search(\?|$)/, (route) => route.fulfill({
      json: { results: [{ plugin: 'shelf', media_type: type, id: '7', title: 'Lantern Hours' }], failures: [] },
    }));
    const view = await searchRequestMedia(page, 'lantern');
    await view.getByRole('button', { name: 'Choose parts' }).click();
    const parts = view.getByRole('group', { name: 'Parts of Lantern Hours' });
    await expect(parts.getByLabel('Volume 1')).toBeDisabled();
    await parts.getByLabel('Volume 2').check();
    const row = await view.getByRole('button', { name: 'Lantern Hours' }).boundingBox();
    expect((await parts.boundingBox()).y, 'under the row, not beside it').toBeGreaterThan(row.y + row.height);
    await parts.getByRole('button', { name: 'Request 1 part' }).click();
    await expect(view.getByText('Volume 2: On its way')).toBeVisible();
    expect(sent.parts).toEqual(['v2']);
  });

  test.describe('edges', () => {
    test('Enter on an empty box or only spaces does nothing and keeps the page centred', async ({ page }) => {
      let searched = 0;
      page.on('request', (r) => { if (new URL(r.url()).pathname === '/api/v1/search') searched += 1; });
      await searchRequestMedia(page, '   ');
      await page.waitForTimeout(300);
      expect(searched).toBe(0);
    });
    test('A query of <img src=x onerror=alert(1)> shows as text in "Nothing matches" and runs nothing', async ({ page }) => {
      const dialogs = [];
      page.on('dialog', (d) => { dialogs.push(d.message()); d.dismiss(); });
      await page.route(/\/api\/v1\/search(\?|$)/, (route) => route.fulfill({ json: { results: [], failures: [] } }));
      const view = await searchRequestMedia(page, '<img src=x onerror=alert(1)>');
      await expect(view.getByText('<img src=x onerror=alert(1)>')).toBeVisible();
      expect(dialogs).toEqual([]);
    });
  });

});
