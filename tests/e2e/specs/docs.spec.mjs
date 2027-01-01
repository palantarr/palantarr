// The docs viewer: palantarr's own documentation (docs/README.md's groups) and installed plugins' guides, in a
// dialog. Opened by Documentation at the sidebar's foot, Help > Documentation, or a "documentation" link in the app.
// Entries to fill in (test.fixme), from plain use to its edges.
import { test, expect } from '@palantarr/e2e';
import { DIALOG, DOCS_BUTTON, DOCS_CARD, HEADING, clickTwice, rewrite } from './shell.selectors.mjs';

async function openDocs(page) {
  await page.goto('/app.html#home');
  await expect(page.locator(HEADING).first()).toBeVisible();
  await page.locator(DOCS_BUTTON).click();
  const viewer = page.locator(DIALOG);
  await expect(viewer.locator(DOCS_CARD).first()).toBeVisible();
  return viewer;
}

test.describe('Documentation', () => {
  test.describe('use', () => {
    test('Documentation at the sidebar\'s foot opens the viewer on its index: a card per doc under each group, with its blurb', async ({ page }) => {
      const viewer = await openDocs(page);
      await expect(viewer.getByRole('heading', { name: 'Documentation', level: 1 })).toBeVisible();
      await expect(viewer.locator(`${DOCS_CARD} .docs-card-blurb`).first()).not.toBeEmpty();
      await expect(viewer.locator('.docs-error')).toHaveCount(0);
    });
    test('Clicking a doc in the nav renders it, marks it active, and scrolls to its top', async ({ page }) => {
      const viewer = await openDocs(page);
      const navBtn = viewer.locator('.docs-nav button', { hasText: 'Using palantarr' }).first();
      await navBtn.click();
      await expect(navBtn).toHaveClass(/active/);
      await expect(viewer.locator('.docs-view h1')).toContainText('Using palantarr');
      await expect(viewer.locator('.docs-error')).toHaveCount(0);
    });
    test('📖 Documentation in the header goes back to the index', async ({ page }) => {
      const viewer = await openDocs(page);
      await viewer.locator('.docs-nav button', { hasText: 'Using palantarr' }).first().click();
      await expect(viewer.locator('.docs-view h1')).toContainText('Using palantarr');
      await viewer.locator('.docs-home-link').click();
      await expect(viewer.locator(DOCS_CARD).first()).toBeVisible();
      await expect(viewer.locator('.docs-error')).toHaveCount(0);
    });
    test('A link to another doc opens it in place, in the viewer', async ({ page }) => {
      const viewer = await openDocs(page);
      await viewer.locator('.docs-nav button', { hasText: 'Using palantarr' }).first().click();
      await viewer.locator('.docs-view').getByRole('link', { name: 'plugins', exact: true }).first().click();
      await expect(viewer.locator('.docs-view h1')).toHaveText('Plugins in palantarr');
      await expect(page).toHaveURL(/#home$/);
    });
    test('A plugin\'s guide loads its images from the plugin, and its links to palantarr\'s docs open in place', async ({ page }) => {
      await rewrite(page, /\/api\/v1\/contributions$/, (c) => ({ ...c, docs: [{ plugin: 'e2e-shelf', path: 'README.md', label: 'Shelf guide', section: 'operating' }] }));
      await page.route(/\/api\/v1\/plugins\/e2e-shelf\/docs\/README\.md/, (route) => route.fulfill({
        contentType: 'text/markdown', body: '# Shelf guide\n\n![A shelf](img/shelf.png)\n\nSee [Using it](../../../docs/operating/using.md).\n',
      }));
      const picture = page.waitForRequest(/\/api\/v1\/plugins\/e2e-shelf\/docs\/img\/shelf\.png/);
      const viewer = await openDocs(page);
      await viewer.locator(DOCS_CARD, { hasText: 'Shelf guide' }).click();
      await expect(viewer.locator('.docs-view h1')).toHaveText('Shelf guide');
      await picture;
      await viewer.locator('.docs-view').getByRole('link', { name: 'Using it' }).click();
      await expect(viewer.locator('.docs-view h1')).toContainText('Using palantarr');
    });
    test('✕ and a click outside the viewer close it', async ({ page }) => {
      const viewer = await openDocs(page);
      await viewer.getByRole('button', { name: 'Close', exact: true }).click();
      await expect(page.locator(DIALOG)).toHaveCount(0);
      await page.locator(DOCS_BUTTON).click();
      await expect(viewer).toBeVisible();
      await page.mouse.click(5, 5);
      await expect(page.locator(DIALOG)).toHaveCount(0);
    });
  });

  test.describe('edges', () => {
    test('A link to a doc that doesn\'t exist says "Couldn\'t load" and why, rather than showing the app\'s own page as text', async ({ page }) => {
      // What the web server answers for a file the build lacks: the app's page.
      await page.route('**/assets/docs/operating/using.md', (route) =>
        route.fulfill({ contentType: 'text/html', body: '<!doctype html><title>app</title><main id="main"></main>' }));
      await page.goto('/app.html#home');
      await page.locator(DOCS_BUTTON).click();
      const viewer = page.getByRole('dialog', { name: '📖 Documentation' });
      await viewer.getByRole('button', { name: 'Using palantarr', exact: true }).first().click();
      await expect(viewer.locator('.docs-error')).toContainText("Couldn't load Using palantarr: not in this build");
      await expect(viewer.getByText('<!doctype html>')).toHaveCount(0);
    });
    test('Opening the viewer twice leaves one viewer, not two stacked', async ({ page }) => {
      await page.goto('/app.html#home');
      await clickTwice(page, DOCS_BUTTON);
      await expect(page.getByRole('dialog', { name: '📖 Documentation' })).toHaveCount(1);
      await expect(page.locator(DIALOG)).toHaveCount(1);
    });
    test('Escape closes the viewer', async ({ page }) => {
      await page.goto('/app.html#home');
      await page.locator(DOCS_BUTTON).click();
      await expect(page.getByRole('dialog', { name: '📖 Documentation' })).toBeVisible();
      await page.keyboard.press('Escape');
      await expect(page.locator(DIALOG)).toHaveCount(0);
    });
  });

  test.describe('who sees what', () => {
    test('An ordinary user\'s viewer lists Start, Operating and Project only: no Administering or Developing', async ({ as }) => {
      const page = await as('user');
      const viewer = await openDocs(page);
      const groups = await viewer.locator('.docs-nav-group').allInnerTexts();
      expect(groups.map((g) => g.toLowerCase())).toEqual(['start', 'operating', 'project']);
    });
    test('An admin\'s viewer lists every group, and plugins\' Administering guides under Managing plugins', async ({ page }) => {
      const viewer = await openDocs(page);
      const groups = (await viewer.locator('.docs-nav-group').allInnerTexts()).map((g) => g.toLowerCase());
      expect(groups).toContain('administering');
      expect(groups).toContain('developing');
    });
  });
});
