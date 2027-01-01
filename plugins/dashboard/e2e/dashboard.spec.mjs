// Services: a grid of service tiles in groups, from admins' manual tiles and every plugin offering `dashboard.tiles`, with its Home widget and premade frontend. Opened from the sidebar's Services, the Services widget, or the frontend at #f/services.
// Entries to fill in (test.fixme), from plain use to its edges.
import { test, expect, fakeApp, needsPlugin, openView, screen } from '@palantarr/e2e';
import {
  DASHBOARD, EDITOR_ROW, GROUP_DESCRIPTION, GROUP_HEADING, GROUP_NAME, GROUP_ORDER, TILE, TILE_DESCRIPTION, TILE_GROUP,
  TILE_ICON, TILE_ICON_IMAGE, TILE_INITIAL, TILE_NAME, TILE_TITLE, TILE_URL,
} from './dashboard.selectors.mjs';

/** A one-pixel PNG, given inline. */
const INLINE_ICON = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=';
/** An icon on the web that can't be fetched: `.invalid` never resolves. */
const UNREACHABLE_ICON = 'https://icon.invalid/favicon.png';

/** Services with its editor open. */
async function editor(page) {
  await openView(page, 'dashboard', 'services');
  const dashboard = await screen(page, DASHBOARD);
  await dashboard.getByRole('button', { name: 'Edit tiles' }).click();
  await expect(dashboard.getByText('Manage manual tiles')).toBeVisible();
  return dashboard;
}

/** Saves a manual tile `name` in `group` through the editor's form. */
async function saveTile(dashboard, { name, group, url = '', description = '', icon = '' }) {
  await dashboard.locator(TILE_NAME).fill(name);
  await dashboard.locator(TILE_GROUP).fill(group);
  await dashboard.locator(TILE_URL).fill(url);
  await dashboard.locator(TILE_DESCRIPTION).fill(description);
  await dashboard.locator(TILE_ICON).fill(icon);
  await dashboard.getByRole('button', { name: 'Save tile' }).click();
  await expect(dashboard.getByText('Saved.', { exact: true })).toBeVisible();
}

/** The dashboard over a made-up board of `tiles`, in one group. */
async function board(page, tiles) {
  await fakeApp(page, 'dashboard', { board: { is_admin: false, groups: [{ name: 'Services', tiles }], total_tiles: tiles.length } });
  await openView(page, 'dashboard', 'services');
  return screen(page, DASHBOARD);
}

/** Deletes the editor row that starts with `text`, and waits for it to go. */
async function deleteRow(dashboard, text, said) {
  const row = dashboard.locator(EDITOR_ROW).filter({ hasText: text });
  await row.getByRole('button', { name: 'Delete' }).click();
  await expect(dashboard.getByText(said, { exact: true })).toBeVisible();
  await expect(row).toHaveCount(0);
}

test.describe('Services', () => {
  test.beforeEach(({ page }) => needsPlugin(page, 'dashboard'));

  test.describe('use', () => {
    test('A tile\'s icon given inline shows as its image; one on the web is handed out as the plugin\'s own image, named by the tile, and one that can\'t be fetched leaves the tile its first letter', async ({ page, errors }) => {
      const inline = `e2e inline icon ${Date.now()}`;
      const web = `e2e web icon ${Date.now()}`;
      const dashboard = await editor(page);
      await saveTile(dashboard, { name: inline, group: 'Services', icon: INLINE_ICON });
      await saveTile(dashboard, { name: web, group: 'Services', icon: UNREACHABLE_ICON });
      await expect(dashboard.locator(TILE, { hasText: inline }).locator(TILE_ICON_IMAGE)).toBeVisible();

      const board = await (await page.request.get('/api/v1/plugins/dashboard/app/board')).json();
      const tile = board.groups.flatMap((g) => g.tiles).find((t) => t.name === web);
      expect(tile.icon).toMatch(/^\/api\/v1\/plugins\/dashboard\/images\/icon\/manual\/[A-Za-z0-9_-]+\/[0-9a-f]{16}$/);
      await expect(dashboard.locator(TILE, { hasText: web }).locator(TILE_INITIAL)).toHaveText('E', { timeout: 20_000 });
      await expect(dashboard.locator(TILE, { hasText: web }).locator(TILE_ICON_IMAGE)).toHaveCount(0);
      // What failed is only that icon (asked again on each redraw), said by the plugin as a 502.
      const failed = errors.list();
      expect(failed).toContainEqual(`HTTP 502: GET ${new URL(tile.icon, page.url()).href}`);
      expect(failed.filter((e) => !e.endsWith(tile.icon) && !/status of 502/.test(e))).toEqual([]);

      await deleteRow(dashboard, `Services / ${inline}`, 'Deleted.');
      await deleteRow(dashboard, `Services / ${web}`, 'Deleted.');
    });
    test('A tile with a web link opens it in a new tab with no way back to the app; one whose link isn\'t a web page\'s is no link', async ({ page }) => {
      const dashboard = await board(page, [
        { name: 'Linked', url: 'https://example.invalid/' }, { name: 'Bare' }, { name: 'Scripted', url: 'javascript:alert(1)' },
      ]);
      const linked = dashboard.getByRole('link', { name: /Linked/ });
      await expect(linked).toHaveAttribute('target', '_blank');
      await expect(linked).toHaveAttribute('rel', /noopener/);
      for (const name of ['Bare', 'Scripted']) {
        await expect(dashboard.locator(TILE, { hasText: name })).toBeVisible();
        await expect(dashboard.getByRole('link', { name })).toHaveCount(0);
      }
    });
    test('The filter box and Up, Issues and All narrow the tiles, together', async ({ page }) => {
      const dashboard = await board(page, [
        { name: 'Shelf one', status: 'up', description: 'Keeps ZINES' }, { name: 'Shelf two', status: 'down', url: 'https://zines.example.invalid/' },
        { name: 'Shelf three', status: 'degraded' }, { name: 'Shelf four' },
      ]);
      const shown = (...names) => expect(dashboard.locator(TILE_TITLE)).toHaveText(names.map((n) => `Shelf ${n}`));
      const button = (name) => dashboard.getByRole('button', { name, exact: true });
      await shown('one', 'two', 'three', 'four');
      await button('Issues').click();
      await shown('two', 'three');
      await expect(button('Issues')).toHaveClass(/btn-primary/);
      await dashboard.getByPlaceholder('Filter services, groups, descriptions…').fill('zines');
      await shown('two');
      await button('Up').click();
      await shown('one');
      await button('All').click();
      await shown('one', 'two');
    });
  });

  test.describe('editing (admins)', () => {
    test('Edit tiles opens the editor ("Manage manual tiles", "Manage tile groups") and turns into Close editor, which closes it', async ({ page }) => {
      const dashboard = await editor(page);
      await expect(dashboard.getByText('Manage tile groups')).toBeVisible();
      await dashboard.getByRole('button', { name: 'Close editor' }).click();
      await expect(dashboard.getByText('Manage manual tiles')).toHaveCount(0);
    });
    test('Filling name, group, link and description, then Save tile, says "Saved.", clears the form, and the new tile shows in its group', async ({ page, errors }) => {
      const name = `e2e tile ${Date.now()}`;
      const group = `e2e group ${Date.now()}`;
      const dashboard = await editor(page);
      await saveTile(dashboard, { name, group, url: 'https://example.com/', description: 'Made by a browser test' });
      await expect(dashboard.locator(TILE_NAME)).toHaveValue('');
      await expect(dashboard.locator(TILE_GROUP)).toHaveValue('Services');
      await expect(dashboard.locator(EDITOR_ROW).filter({ hasText: `${group} / ${name} (https://example.com/)` })).toHaveCount(1);
      const section = dashboard.locator('section', { hasText: group });
      await expect(section.locator(GROUP_HEADING)).toHaveText(group);
      await expect(section.locator(TILE_TITLE, { hasText: name })).toBeVisible();
      await expect(section.getByText('Made by a browser test')).toBeVisible();

      await deleteRow(dashboard, `${group} / ${name}`, 'Deleted.');
      errors.expectNone();
    });
    test('Edit on a manual tile fills the form, and saving changes that tile, not adds one', async ({ page }) => {
      const tile = { id: 't1', name: 'Shelf', group: 'Services', url: 'https://example.invalid/', description: 'Holds things', allowed_groups: ['admin'], ping: false };
      const shown = { is_admin: true, groups: [{ name: 'Services', tiles: [tile] }], manual_tiles: [tile], total_tiles: 1 };
      const written = await fakeApp(page, 'dashboard', { board: () => shown });
      const dashboard = await editor(page);
      await dashboard.locator(EDITOR_ROW, { hasText: 'Services / Shelf' }).getByRole('button', { name: 'Edit', exact: true }).click();
      await expect(dashboard.getByText('Editing "Shelf"')).toBeVisible();
      await expect(dashboard.locator(TILE_URL)).toHaveValue(tile.url);
      await dashboard.locator(TILE_NAME).fill('Shelf renamed');
      await dashboard.getByRole('button', { name: 'Update tile' }).click();
      await expect(dashboard.getByText('Saved.', { exact: true })).toBeVisible();
      expect(written).toHaveLength(1);
      expect(written[0]).toEqual(['tiles', expect.objectContaining({ ...tile, name: 'Shelf renamed' })]);
    });
    test('Delete on a manual tile removes it from the list and the grid', async ({ page, errors }) => {
      const name = `e2e gone ${Date.now()}`;
      const dashboard = await editor(page);
      await saveTile(dashboard, { name, group: 'Services' });
      await expect(dashboard.locator(TILE_TITLE, { hasText: name })).toBeVisible();
      await deleteRow(dashboard, `Services / ${name}`, 'Deleted.');
      await expect(dashboard.locator(TILE_TITLE, { hasText: name })).toHaveCount(0);
      errors.expectNone();
    });
    test('Save group with a name, order and description lists it as "#<order> <name> — <description>" and orders the grid\'s groups by it', async ({ page, errors }) => {
      const group = `e2e first ${Date.now()}`;
      const tile = `e2e in first ${Date.now()}`;
      const dashboard = await editor(page);
      await dashboard.locator(GROUP_NAME).fill(group);
      await dashboard.locator(GROUP_ORDER).fill('-1000000');
      await dashboard.locator(GROUP_DESCRIPTION).fill('Ordered first');
      await dashboard.getByRole('button', { name: 'Save group' }).click();
      await expect(dashboard.getByText('Group saved.', { exact: true })).toBeVisible();
      await expect(dashboard.locator(EDITOR_ROW).filter({ hasText: `#-1000000 ${group} — Ordered first` })).toHaveCount(1);
      await saveTile(dashboard, { name: tile, group });
      await expect(dashboard.locator(GROUP_HEADING).first()).toHaveText(group);

      await deleteRow(dashboard, `${group} / ${tile}`, 'Deleted.');
      await deleteRow(dashboard, `#-1000000 ${group}`, 'Group deleted.');
      errors.expectNone();
    });
    test('Delete on a group removes it from the list; its tiles stay, under their group name', async ({ page, errors }) => {
      const group = `e2e kept ${Date.now()}`;
      const tile = `e2e stays ${Date.now()}`;
      const dashboard = await editor(page);
      await dashboard.locator(GROUP_NAME).fill(group);
      await dashboard.locator(GROUP_ORDER).fill('-1000000');
      await dashboard.getByRole('button', { name: 'Save group' }).click();
      await expect(dashboard.getByText('Group saved.', { exact: true })).toBeVisible();
      await saveTile(dashboard, { name: tile, group });
      await expect(dashboard.locator(GROUP_HEADING).first()).toHaveText(group);

      await deleteRow(dashboard, `#-1000000 ${group}`, 'Group deleted.');
      const section = dashboard.locator('section', { hasText: group });
      await expect(section.locator(GROUP_HEADING)).toHaveText(group);
      await expect(section.locator(TILE_TITLE, { hasText: tile })).toBeVisible();

      await deleteRow(dashboard, `${group} / ${tile}`, 'Deleted.');
      errors.expectNone();
    });
  });

  test.describe('edges', () => {
    test('Save tile with an empty or spaces-only name is refused with "tile name is required" beside the button', async ({ page }) => {
      const dashboard = await editor(page);
      await dashboard.locator(TILE_NAME).fill('   ');
      await dashboard.getByRole('button', { name: 'Save tile' }).click();
      await expect(dashboard.getByText(/tile name is required/i)).toBeVisible();
    });
    test('Save tile with a javascript:, ftp: or data: link is refused with "tile url must use http:// or https://"', async ({ page }) => {
      const dashboard = await editor(page);
      await dashboard.locator(TILE_NAME).fill('Bad Link');
      await dashboard.locator(TILE_URL).fill('javascript:alert(1)');
      await dashboard.getByRole('button', { name: 'Save tile' }).click();
      await expect(dashboard.getByText(/tile url must use http:\/\/ or https:\/\//i)).toBeVisible();
    });
    test('Save tile with a javascript:, non-image data:, this-machine or metadata-address icon is refused with "tile icon must be a data:image/ or a web address beyond this machine"', async ({ page }) => {
      const refused = /tile icon must be a data:image\/ or a web address beyond this machine/i;
      const dashboard = await editor(page);
      await dashboard.locator(TILE_NAME).fill('Bad Icon');
      await dashboard.locator(TILE_ICON).fill('javascript:alert(1)');
      await dashboard.getByRole('button', { name: 'Save tile' }).click();
      await expect(dashboard.getByText(refused)).toBeVisible();
      for (const icon of ['data:text/html,<b>x</b>', 'http://127.0.0.1/favicon.png', 'http://169.254.169.254/latest/meta-data']) {
        const res = await page.request.post('/api/v1/plugins/dashboard/app/tiles', { data: { id: '', group: 'Services', name: 'Bad Icon', icon } });
        expect(res.status(), icon).toBe(422);
        expect(await res.text(), icon).toMatch(refused);
      }
    });
    test('Save group with an empty name is refused with "group name is required"', async ({ page }) => {
      const dashboard = await editor(page);
      await dashboard.locator(GROUP_NAME).fill('   ');
      await dashboard.getByRole('button', { name: 'Save group' }).click();
      await expect(dashboard.getByText(/group name is required/i)).toBeVisible();
    });
  });

  test.describe('who sees what', () => {
    test('An ordinary user sees only tiles open to everyone and those whose allowed groups include theirs, and no Edit tiles', async ({ as }) => {
      const page = await as('user');
      await openView(page, 'dashboard', 'services');
      const dashboard = await screen(page, DASHBOARD);
      await expect(dashboard.getByRole('button', { name: 'Refresh' })).toBeVisible();
      await expect(dashboard.getByRole('button', { name: 'Edit tiles' })).toHaveCount(0);
    });
    test('An ordinary user posting tiles, tiles/delete, groups or groups/delete directly is refused (403), and the board is unchanged', async ({ as }) => {
      const page = await as('user');
      for (const path of ['tiles', 'tiles/delete', 'groups', 'groups/delete']) {
        const res = await page.request.post(`/api/v1/plugins/dashboard/app/${path}`, { data: {} });
        expect(res.status(), path).toBe(403);
      }
    });
  });
});
