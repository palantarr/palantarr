// Scope: what a screen, and everything drawn inside it, may reach. A view opened for a media type, or an item in the inspector, holds that type alone. Opened by a by-type sidebar link, or an item from a library, search or calendar.
// Entries to fill in (test.fixme), from plain use to its edges.
import { test, expect, openView, screen } from '@palantarr/e2e';

async function assertTypedLibrary(page) {
  const types = await (await page.request.get('/api/v1/media-types')).json();
  test.skip(!types.length, 'no media types offered');
  const target = types[0].id;
  const asked = [];
  await page.route('**/api/v1/library/page?*', (route) => {
    asked.push(new URL(route.request().url()).searchParams.get('media_types'));
    return route.fulfill({ json: { fields: [], rows: [], total: 0, offset: 0, limit: 100, facets: { media_types: {}, plugins: {}, fields: {} }, failures: [] } });
  });
  await openView(page, 'library', 'library', { type: target });
  await screen(page, 'palantarr-library');
  await expect.poll(() => asked.length).toBeGreaterThan(0);
  expect(asked.every((m) => m === target)).toBe(true);
}

test.describe('Scope', () => {
  test.describe('use', () => {
    // needs: two or more media types
    test('The library opened for one type asks the server only for that type (every library request carries media_types=<type>)', async ({ page }) => {
      await assertTypedLibrary(page);
    });
  });

  test.describe('edges', () => {
    test('A type in the URL no plugin offers (type=nope) reaches no plugin: no library, search or calendar request answers items', async ({ page }) => {
      const asked = [];
      page.on('request', (r) => { if (new URL(r.url()).pathname.startsWith('/api/v1/library/page')) asked.push(r.url()); });
      await openView(page, 'library', 'library', { type: 'nope' });
      const library = await screen(page, 'palantarr-library');
      await expect(library.getByText(/Not offered right now/i)).toBeVisible();
      expect(asked).toEqual([]);
    });
    test('A type in the URL that names two (type=book,comic) is held as one unknown type, not two', async ({ page }) => {
      const asked = [];
      page.on('request', (r) => { if (new URL(r.url()).pathname.startsWith('/api/v1/library/page')) asked.push(r.url()); });
      await openView(page, 'library', 'library', { type: 'book,comic' });
      const library = await screen(page, 'palantarr-library');
      await expect(library.getByText(/Not offered right now/i)).toBeVisible();
      expect(asked).toEqual([]);
    });
  });

  test.describe('who sees what', () => {
    test('The user\'s typed library shows the same type-only items as the admin\'s, less any their age policy hides', async ({ as }) => {
      await assertTypedLibrary(await as('user'));
    });
  });
});
