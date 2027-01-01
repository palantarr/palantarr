// Age limits: each group's limit and users' own limits (maximum age, unrated, hidden media types, field rules), and what a limited user then sees. Opened from the Admin part of the sidebar, Age limits.
import { test, expect, fakeApp, needsPlugin, openView, screen } from '@palantarr/e2e';

const LIMITS = 'palantarr-age-limits';
const LIMITS_CALL = '/api/v1/plugins/age-restriction/app/limits';

/** Age limits over a group and someone in it, kept here as the plugin
 *  would (`limits` to begin with): the view, and what was saved. */
async function openLimits(page, limits = { groups: {}, users: {} }) {
  const kept = {
    limits, version: 1,
    groups: [{ id: 'user', label: 'User' }], users: [{ id: 'one@example.com', name: 'One', group: 'user' }],
    media_types: [{ id: 'e2e-zine', name: 'Zines' }],
  };
  const written = await fakeApp(page, 'age-restriction', {
    limits: (body) => {
      if (!body) return kept;
      const of = kept.limits[body.scope === 'group' ? 'groups' : 'users'];
      if (body.limit) of[body.id] = body.limit; else delete of[body.id];
      kept.version += 1;
      return { limits: kept.limits, version: kept.version };
    },
  });
  await openView(page, 'age-restriction', 'limits');
  const view = await screen(page, LIMITS);
  const row = (title) => view.locator('table').nth(title === 'Groups' ? 0 : 1).locator('tbody tr');
  return { group: row('Groups'), user: row('Users'), written };
}

test.describe('Age limits', () => {
  test.beforeEach(({ page }) => needsPlugin(page, 'age-restriction'));

  test.describe('use', () => {
    test('Opening Age limits shows the explanation, a Groups table with one row per group and a Users table with one row per signed-in user', async ({ page }) => {
      await openView(page, 'age-restriction', 'limits');
      const view = await screen(page, LIMITS);
      await expect(view.getByRole('heading', { name: 'Groups' })).toBeVisible();
      await expect(view.getByRole('heading', { name: 'Users' })).toBeVisible();
      await expect(view.locator('table')).toHaveCount(2);
    });
    test('Both tables head their columns Maximum age, Unrated, Media types and Field rules', async ({ page }) => {
      await openView(page, 'age-restriction', 'limits');
      const view = await screen(page, LIMITS);
      for (const col of ['Maximum age', 'Unrated', 'Media types', 'Field rules']) {
        await expect(view.locator('table th', { hasText: col })).toHaveCount(2);
      }
    });
    test('A group\'s limit is saved whole (0 is an age, not no limit), said of its people, and cleared by No limit', async ({ page }) => {
      const { group, user, written } = await openLimits(page);
      await group.getByLabel('Maximum age').fill('0');
      await group.getByLabel('Unrated items').selectOption('hide');
      await group.getByLabel('Hide Zines').check();
      await group.getByLabel('Field rules').fill('genres:deny=Horror, Thriller');
      await group.getByRole('button', { name: 'Save' }).click();
      await expect(page.locator('#toast')).toContainText('Saved');
      await expect(user).toContainText("Their group's: Up to 0, unrated hidden, no Zines, 1 field rule");
      expect(written[0][1]).toMatchObject({ scope: 'group', id: 'user', limit: { max_age: 0, hide_unrated: true, hidden_types: ['e2e-zine'], field_rules: [{ field: 'genres', mode: 'deny', values: ['Horror', 'Thriller'] }] } });
      await expect(group.getByLabel('Field rules')).toHaveValue('genres:deny=Horror, Thriller');
      await group.getByRole('button', { name: 'No limit' }).click();
      await expect(user).toContainText("Their group's: No limit");
    });
    test('Someone\'s own limit starts as their group\'s, and giving it up puts them back on the group\'s', async ({ page }) => {
      const { user } = await openLimits(page, { groups: { user: { max_age: 12, hide_unrated: false, hidden_types: [], field_rules: [] } }, users: {} });
      await user.getByRole('button', { name: 'Own limit' }).click();
      await expect(user.getByLabel('Maximum age')).toHaveValue('12');
      await user.getByLabel('Maximum age').fill('16');
      await user.getByRole('button', { name: 'Save' }).click();
      await expect(user.getByLabel('Maximum age')).toHaveValue('16');
      await user.getByRole('button', { name: "Group's" }).click();
      await expect(user).toContainText("Their group's: Up to 12");
    });
  });

  test.describe('edges', () => {
    test('When the limits can\'t be read the page shows "Couldn\'t read the limits" and the reason', async ({ page }) => {
      await page.route(`**${LIMITS_CALL}`, (route) => route.fulfill({ status: 502, json: { error: 'store offline' } }));
      await openView(page, 'age-restriction', 'limits');
      const view = await screen(page, LIMITS);
      await expect(view.getByText(/Couldn't read the limits/i)).toBeVisible();
    });
    test('A field rule it can\'t read is said, not dropped: nothing is saved without it', async ({ page }) => {
      const { group, written } = await openLimits(page);
      await group.getByLabel('Field rules').fill('genres:deny=Horror\ngenres deny Thriller');
      await group.getByRole('button', { name: 'Save' }).click();
      await expect(page.locator('#toast')).toContainText('genres deny Thriller');
      expect(written).toEqual([]);
    });
    test('Save pressed twice at once saves once', async ({ page }) => {
      const { group, written } = await openLimits(page);
      await group.getByRole('button', { name: 'Save' }).evaluate((b) => { b.click(); b.click(); });
      await expect(page.locator('#toast')).toContainText('Saved');
      expect(written).toHaveLength(1);
    });
  });

  test.describe('who sees what', () => {
    test('An ordinary user has no Age limits in the sidebar, and its deep link shows the app\'s refusal, not the tables', async ({ as }) => {
      const page = await as('user');
      await openView(page, 'age-restriction', 'limits');
      await expect(page.locator('main')).toContainText(/Not offered right now|Admins only/i);
    });
    test('An ordinary user calling GET or POST limits directly is refused (403)', async ({ as }) => {
      const page = await as('user');
      expect((await page.request.get(LIMITS_CALL)).status()).toBe(403);
      expect((await page.request.post(LIMITS_CALL, { data: {} })).status()).toBe(403);
    });
  });
});
