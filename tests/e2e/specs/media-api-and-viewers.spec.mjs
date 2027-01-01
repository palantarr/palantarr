// End-to-end verification of the Public Media API (/api/media/v1), short-lived
// asset grant URLs, progress bounds validation, and the item inspector viewer
// button + remembered default picker.
// Each viewer's own tests are in its plugin's e2e folder.
import { test, expect, titleWithFile } from '@palantarr/e2e';
import { INSPECTOR, PALETTE, PALETTE_INPUT, SEARCH_API, SEARCH_BUTTON, probeItem } from './shell.selectors.mjs';

const PLAYS = /^(audio|video)\//i;

/** The first bytes of `row`'s first file (of a type `type` passes), by the
 *  URL its grant gives. `row` has its files on the stack's own disk: one an
 *  outside host serves fails when that host does, so those are the live
 *  tests' (tests/e2e-integration/tests/dev_media.rs). */
async function firstBytes(page, row, type = /./) {
  const at = `/api/v1/downloads/${[row.plugin, row.media_type, row.id].map(encodeURIComponent).join('/')}`;
  const of = `${row.plugin} ${row.media_type} "${row.title}"`;
  const listed = await page.request.get(`${at}/assets`);
  expect(listed.status(), `${of}: ${await listed.text()}`).toBe(200);
  const asset = (await listed.json()).assets.find((a) => type.test(a.content_type || ''));
  expect(asset, `${of} has a file to open`).toBeTruthy();
  const minted = await page.request.post(`${at}/grant/${encodeURIComponent(asset.id)}`);
  expect(minted.status(), `${of}'s grant`).toBe(200);
  const { url, expires_in } = await minted.json();
  expect(url).toMatch(/^\/api\/v1\/asset-grants\//);
  const res = await page.request.get(url, { headers: { Range: 'bytes=0-15' } });
  expect([200, 206], `${of}: ${res.ok() ? '' : await res.text()}`).toContain(res.status());
  return { expires_in, res };
}

test.describe('Public media API & viewers', () => {
  test('serves OpenAPI 3.1.0, merged media endpoints, and hides admin routes', async ({ page }) => {
    await page.goto('/app.html#home');

    const openapi = await page.request.get('/api/media/v1/openapi.json');
    expect(openapi.status()).toBe(200);
    expect(openapi.headers()['content-type']).toContain('application/openapi+json');
    const spec = await openapi.json();
    expect(spec.openapi).toBe('3.1.0');
    expect(spec.paths['/api/media/v1/library/page']).toBeTruthy();
    expect(spec.paths['/api/media/v1/progress/{plugin}/{media_type}/{item_id}']).toBeTruthy();

    for (const path of ['/api/media/v1/media-types', '/api/media/v1/library/summary', '/api/media/v1/library/page?limit=2']) {
      const r = await page.request.get(path);
      expect(r.status(), path).toBe(200);
    }

    for (const adminPath of ['/api/media/v1/users', '/api/media/v1/plugins', '/api/media/v1/doctor']) {
      const r = await page.request.get(adminPath);
      expect(r.status(), adminPath).toBe(404);
    }
  });

  test('validates progress bounds and mints short-lived asset grant URLs', async ({ page }) => {
    await page.goto('/app.html#home');

    const libRes = await page.request.get('/api/media/v1/library/page?limit=25');
    expect(libRes.status()).toBe(200);
    const { rows = [] } = await libRes.json();
    test.skip(!rows.length, 'no items in live library');

    const first = rows[0];
    const progressPath = `/api/media/v1/progress/${encodeURIComponent(first.plugin)}/${encodeURIComponent(first.media_type)}/${encodeURIComponent(first.id)}`;
    const getProg = await page.request.get(progressPath);
    expect(getProg.status()).toBe(200);

    const badPos = await page.request.put(progressPath, {
      data: { item_id: first.id, media_type: first.media_type, position: 1.5 },
    });
    expect(badPos.status()).toBe(400);

    const badCursor = await page.request.put(progressPath, {
      data: { item_id: first.id, media_type: first.media_type, cursor: 'bad\nline' },
    });
    expect(badCursor.status()).toBe(400);

    const held = await titleWithFile(page, /./);
    expect(held, 'a title with its files on the stack\'s own disk').toBeTruthy();
    const { expires_in, res } = await firstBytes(page, held);
    expect(expires_in).toBeGreaterThanOrEqual(60);
    expect(res.headers()['cache-control']).toBe('private, no-store');
  });

  test('inspector shows one primary viewer button, a picker for multiple matches, and the one chosen opens first next time', async ({ page }) => {
    await page.route('**/api/v1/contributions', async (route) => {
      const resp = await route.fetch();
      const json = await resp.json();
      // Component viewers, offered for any plugin's items (a link viewer
      // only for its own plugin's).
      const open = { kind: 'component', ui: { module: 'reader.js', element: 'e2e-reader' } };
      json.viewers = [
        ...(json.viewers || []),
        { plugin: 'reader-one', id: 'epub', label: 'Reader One', verb: 'read', accepts: ['application/x-palantarr-e2e-book'], open },
        { plugin: 'reader-two', id: 'epub', label: 'Reader Two', verb: 'read', accepts: ['application/x-palantarr-e2e-book'], open },
      ];
      await route.fulfill({ response: resp, json });
    });
    await page.route(SEARCH_API, (route) => route.fulfill({
      json: { results: [probeItem({ title: 'Viewer Test Book', asset_types: ['application/x-palantarr-e2e-book'] })], failures: [] },
    }));

    const openInspector = async () => {
      await page.locator(SEARCH_BUTTON).click();
      await page.locator(PALETTE_INPUT).fill('Viewer Test');
      await page.locator(PALETTE).getByText('Viewer Test Book').click();
      await expect(page.locator(INSPECTOR)).toBeVisible();
    };

    const contribReady = page.waitForResponse((r) => r.url().includes('/api/v1/contributions') && r.status() === 200);
    await page.goto('/app.html#home');
    await contribReady;
    await expect(page.locator('h1')).toHaveText('Home');
    await openInspector();
    await expect(page.locator(INSPECTOR).getByRole('button', { name: 'Read', exact: true })).toBeVisible();
    const picker = page.locator(INSPECTOR).getByRole('combobox', { name: 'Choose what opens it first' });
    await expect(picker).toHaveValue('reader-one:epub');
    await picker.selectOption('reader-two:epub');

    await page.keyboard.press('Escape');
    await expect(page.locator(INSPECTOR)).toBeHidden();
    await openInspector();
    await expect(page.locator(INSPECTOR).getByRole('combobox', { name: 'Choose what opens it first' })).toHaveValue('reader-two:epub');
  });

  test('An item opened from the palette while the app is still reading its plugins gets its viewer button once they are read', async ({ page }) => {
    await page.route('**/api/v1/contributions', async (route) => {
      const resp = await route.fetch();
      const json = await resp.json();
      const open = { kind: 'component', ui: { module: 'reader.js', element: 'e2e-reader' } };
      json.viewers = [...(json.viewers || []), { plugin: 'reader-one', id: 'epub', label: 'Reader One', verb: 'read', accepts: ['application/x-palantarr-e2e-book'], open }];
      await new Promise((r) => setTimeout(r, 2000));
      await route.fulfill({ response: resp, json });
    });
    await page.route(SEARCH_API, (route) => route.fulfill({
      json: { results: [probeItem({ title: 'Early Book', asset_types: ['application/x-palantarr-e2e-book'] })], failures: [] },
    }));
    await page.goto('/app.html#home');
    await page.locator(SEARCH_BUTTON).click();
    await page.locator(PALETTE_INPUT).fill('Early');
    await page.locator(PALETTE).getByText('Early Book').click();
    await expect(page.locator(INSPECTOR)).toBeVisible();
    await expect(page.locator(INSPECTOR).getByRole('button', { name: 'Read', exact: true })).toBeVisible();
  });

  test('verifies playable direct-stream grant URLs for each audio and video media type held here', async ({ page }) => {
    const contribRes = await page.request.get('/api/v1/contributions');
    const { viewers = [] } = await contribRes.json();
    test.skip(!viewers.some((v) => v.plugin === 'palantarr-player'), 'palantarr-player not registered');

    let checked = 0;
    for (const mt of ['music', 'podcast', 'audiobook', 'movie', 'series', 'video']) {
      const libRes = await page.request.get(`/api/media/v1/library/page?media_types=${mt}&limit=100`);
      if (libRes.status() !== 200) continue;
      const { rows = [] } = await libRes.json();
      const item = rows.find((r) => r.files?.length && (r.asset_types || []).some((t) => PLAYS.test(t)));
      if (!item) continue;
      await firstBytes(page, item, PLAYS);
      checked += 1;
    }
    expect(checked, 'types that play, with files on the stack\'s own disk').toBeGreaterThanOrEqual(1);
  });
});
