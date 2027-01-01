// Discover: named lists (Trending, Popular, Upcoming, Recommended, Recent and any a plugin adds) as cover cards, and the admins' Retention rules tab. Opened from the sidebar's Discover, or a Discover widget's rows.
// Entries to fill in (test.fixme), from plain use to its edges.
import { test, expect, needsPlugin, openView, screen } from '@palantarr/e2e';
import {
  COVER, DISCOVER, LISTS_CALL, PREVIEW_CALL, RULES_CALL, RULES_UNREAD, RULE_DAYS, RULE_MEDIA_TYPE, RULE_MIN_GB, RULE_NAME, RULE_ROW,
} from './discover.selectors.mjs';

/** Discover's Retention rules tab, open, its rules read. The lists are
 *  routed empty: they need the plugin approved for `discover`, and aren't
 *  what's tested here. */
async function retentionRules(page) {
  await page.route(`**${LISTS_CALL}`, (route) => route.fulfill({ json: { lists: [], failures: [], is_admin: true } }));
  await openView(page, 'activity', 'discover');
  const discover = await screen(page, DISCOVER);
  await discover.getByRole('button', { name: 'Retention rules' }).click();
  return discover;
}

/** The row of the rule named `name`. */
async function ruleNamed(discover, name) {
  await expect(discover.getByRole('button', { name: '+ Add rule' })).toBeVisible();
  const names = await discover.locator(RULE_NAME).evaluateAll((inputs) => inputs.map((i) => i.value));
  expect(names, 'the rules listed').toContain(name);
  return discover.locator(RULE_ROW).nth(names.indexOf(name));
}

/** Adds a rule named `name` on screen, unsaved; its row. */
async function addRule(discover, name) {
  await discover.getByRole('button', { name: '+ Add rule' }).click();
  const row = discover.locator(RULE_ROW).last();
  await row.locator(RULE_NAME).fill(name);
  return row;
}

test.describe('Discover', () => {
  test.beforeEach(({ page }) => needsPlugin(page, 'activity'));

  test.describe('use', () => {
    test('Each tab, clicked, is highlighted and shows that list\'s cards without re-fetching, and Refresh forces a reload', async ({ page, errors }) => {
      const requests = [];
      await page.route(`**${LISTS_CALL}*`, (route) => {
        requests.push(route.request().url());
        return route.fulfill({
          json: {
            lists: [
              {
                id: 'trending',
                label: 'Trending',
                items: [
                  { id: 'm1', media_type: 'movie', title: 'Trending Film', year: 2025, sources: ['films'] },
                  { id: 'g1', media_type: 'game', title: 'Trending Game', year: 2025, sources: ['games'] },
                ],
              },
              {
                id: 'popular',
                label: 'Popular',
                items: [
                  { id: 'b1', media_type: 'book', title: 'Popular Book', year: 2024, sources: ['books'] },
                ],
              },
            ],
            failures: [],
            is_admin: false,
            cached: requests.length > 1 && !route.request().url().includes('refresh=1'),
          },
        });
      });

      await openView(page, 'activity', 'discover');
      const discover = await screen(page, DISCOVER);
      await expect(discover.getByText('Trending Film')).toBeVisible();
      await expect(discover.getByText('Trending Game')).toBeVisible();
      expect(requests).toHaveLength(1);

      // Switching tabs uses the cached payload with zero extra network calls.
      await discover.getByRole('button', { name: 'Popular' }).click();
      await expect(discover.getByText('Popular Book')).toBeVisible();
      await expect(discover.getByText('Trending Film')).toHaveCount(0);
      expect(requests).toHaveLength(1);

      // Switching back to Trending still does not re-fetch.
      await discover.getByRole('button', { name: 'Trending' }).click();
      await expect(discover.getByText('Trending Film')).toBeVisible();
      expect(requests).toHaveLength(1);

      // Media-type filter pills filter the active list in memory.
      await discover.getByRole('button', { name: /^Games/i }).click();
      await expect(discover.getByText('Trending Game')).toBeVisible();
      await expect(discover.getByText('Trending Film')).toHaveCount(0);
      expect(requests).toHaveLength(1);

      await discover.getByRole('button', { name: /^All/i }).click();
      await expect(discover.getByText('Trending Film')).toBeVisible();
      await expect(discover.getByText('Trending Game')).toBeVisible();

      // Clicking Refresh explicitly bypasses the cache with ?refresh=1.
      await discover.getByRole('button', { name: /Refresh/ }).click();
      await expect.poll(() => requests.length).toBe(2);
      expect(requests[1]).toContain('refresh=1');
      errors.expectNone();
    });
    test('A cover of any shape is whole in its card, and Request / Find opens its title', async ({ page }) => {
      const drawn = (w, h) => `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}"><rect width="100%" height="100%" fill="teal"/></svg>`)}`;
      const shapes = [[600, 600], [1600, 900], [300, 900], [400, 600]];
      const items = shapes.map(([w, h], n) => ({ id: `s${n}`, plugin: 'activity', media_type: 'game', title: `Shape ${n}`, sources: ['games'], image: drawn(w, h) }));
      await page.route(`**${LISTS_CALL}*`, (route) => route.fulfill({ json: { lists: [{ id: 'trending', label: 'Trending', items }], failures: [], is_admin: false } }));
      await openView(page, 'activity', 'discover');
      const discover = await screen(page, DISCOVER);
      const covers = discover.locator(COVER);
      await expect(covers).toHaveCount(shapes.length);
      for (const [n, [w, h]] of shapes.entries()) {
        const shape = () => covers.nth(n).evaluate((img) => (img.naturalWidth ? img.getBoundingClientRect().width / img.getBoundingClientRect().height : 0));
        await expect.poll(async () => Math.abs((await shape()) / (w / h) - 1), { message: `${w}x${h} whole` }).toBeLessThan(0.05);
      }
      const titles = await discover.locator('.dc-title').evaluateAll((t) => t.map((x) => Math.round(x.getBoundingClientRect().top)));
      expect(new Set(titles).size, 'the titles in a line').toBe(1);
      await discover.getByRole('button', { name: 'Request / Find' }).first().click();
      await expect(page.locator('#inspector')).toContainText('Shape 0');
    });
    test('A card\'s cover, from whichever plugin lists the title, is drawn: the image itself, not an empty box', async ({ page, errors }) => {
      await openView(page, 'activity', 'discover');
      const discover = await screen(page, DISCOVER);
      const cover = discover.locator(COVER).first();
      await expect(cover, 'a card with a cover (the stack lists titles with images)').toBeAttached();
      await cover.scrollIntoViewIfNeeded();
      await expect.poll(() => cover.evaluate((img) => img.complete && img.naturalWidth), { message: 'the cover loaded' }).toBeGreaterThan(0);
      errors.expectNone();
    });
  });

  test.describe('retention rules', () => {
    test('Editing a rule\'s name, media type, days and minimum GB, then Save rules, says "Saved.", toasts "Retention rules saved", and a reload shows the same values', async ({ page, errors }) => {
      const name = `e2e rule ${Date.now()}`;
      let discover = await retentionRules(page);
      const row = await addRule(discover, name);
      await row.locator(RULE_MEDIA_TYPE).fill('movie');
      await row.locator(RULE_DAYS).fill('45');
      await row.locator(RULE_MIN_GB).fill('2.5');
      await discover.getByRole('button', { name: 'Save rules' }).click();
      await expect(discover.getByText('Saved.', { exact: true })).toBeVisible();
      await expect(page.getByText('Retention rules saved')).toBeVisible();

      await page.reload();
      discover = await retentionRules(page);
      const saved = await ruleNamed(discover, name);
      await expect(saved.locator(RULE_MEDIA_TYPE)).toHaveValue('movie');
      await expect(saved.locator(RULE_DAYS)).toHaveValue('45');
      await expect(saved.locator(RULE_MIN_GB)).toHaveValue('2.5');

      // Left as found.
      await saved.getByRole('button', { name: 'Remove' }).click();
      await discover.getByRole('button', { name: 'Save rules' }).click();
      await expect(discover.getByText('Saved.', { exact: true })).toBeVisible();
      errors.expectNone();
    });
    test('Preview matches uses the rules as edited on screen, not only as saved', async ({ page, errors }) => {
      const name = `e2e unsaved ${Date.now()}`;
      const discover = await retentionRules(page);
      await addRule(discover, name);
      const asked = page.waitForRequest((r) => r.url().includes(PREVIEW_CALL));
      await discover.getByRole('button', { name: 'Preview matches' }).click();
      const { rules } = (await asked).postDataJSON();
      expect(rules.map((r) => r.name)).toContain(name);
      await expect(discover.getByText(/^Preview: \d+ match\(es\) out of \d+ watched item\(s\)$/)).toBeVisible();
      errors.expectNone();
    });
    test('Preview tags what a rule would delete "Will delete", and a dry run\'s "Dry run"', async ({ page }) => {
      await page.route(`**${PREVIEW_CALL}`, (route) => {
        const [{ dry_run }] = route.request().postDataJSON().rules.slice(-1);
        const found = { plugin: 'e2e-shelf', media_type: 'e2e-zine', item_id: 'z1', title: 'Old Zine', rule: 'e2e', dry_run };
        return route.fulfill({ json: { candidates: [found], total_watched: 1, failures: [] } });
      });
      const discover = await retentionRules(page);
      const row = await addRule(discover, 'e2e unsaved');
      const preview = discover.getByRole('button', { name: 'Preview matches' });
      await preview.click();
      await expect(discover.locator('.tag', { hasText: 'Dry run' })).toBeVisible();
      await expect(discover.getByText('Will delete')).toHaveCount(0);
      await row.getByLabel('Dry run').uncheck();
      await preview.click();
      await expect(discover.locator('.tag', { hasText: 'Will delete' })).toBeVisible();
      await expect(discover.locator('.tag', { hasText: 'Dry run' })).toHaveCount(0);
    });
  });

  test.describe('edges', () => {
    test('When the saved rules can\'t be read the tab says so and Save rules can\'t replace them with an empty list', async ({ page }) => {
      const saves = [];
      await page.route(`**${RULES_CALL}`, (route) => {
        if (route.request().method() !== 'GET') {
          saves.push(route.request().postData());
          return route.continue();
        }
        return route.fulfill({ status: 502, json: { error: 'the store is down' } });
      });
      const discover = await retentionRules(page);
      await expect(discover.getByText(RULES_UNREAD)).toBeVisible();
      await expect(discover.getByRole('button', { name: 'Save rules' })).toHaveCount(0);
      await expect(discover.getByRole('button', { name: '+ Add rule' })).toHaveCount(0);
      expect(saves).toEqual([]);

      // Read again once it can be: the rules, to edit and save.
      await page.unroute(`**${RULES_CALL}`);
      await discover.getByRole('button', { name: 'Retry' }).click();
      await expect(discover.getByRole('button', { name: 'Save rules' })).toBeVisible();
      await expect(discover.getByText(RULES_UNREAD)).toHaveCount(0);
    });
  });

  test.describe('who sees what', () => {
    test('An ordinary user has the lists but no Retention rules, which the server refuses them too (403)', async ({ as }) => {
      const page = await as('user');
      expect((await page.request.get(RULES_CALL)).status()).toBe(403);
      await openView(page, 'activity', 'discover');
      const discover = await screen(page, DISCOVER);
      await expect(discover.getByRole('button', { name: 'Popular' })).toBeVisible();
      await expect(discover.getByRole('button', { name: 'Retention rules' })).toHaveCount(0);
    });
  });
});
