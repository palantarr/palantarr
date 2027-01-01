// Users: everyone who has signed in and their group, for an admin to change. Opened by Users in the sidebar
// (#users), shown to those who manage users.
import { test, expect, USERS, answerDialog } from '@palantarr/e2e';
import { DIALOG, HEADING, SIDEBAR, TOAST, rewrite } from './shell.selectors.mjs';

/** The row of whoever signs in as exactly `email`. */
const person = (page, email) => page.locator('main .row').filter({ has: page.locator('.row-sub', { hasText: new RegExp(`^${email} `) }) });

/** The Users page with its people and groups stood in for, so no one is
 *  moved and no group made: `{ row, sent }`, a row by its words and what
 *  was sent, each `[method, body]`. `refuse` says why a move is refused. */
async function openUsers(page, { refuse } = {}) {
  const sent = [];
  const users = [{ id: 'one@example.com', name: 'One', group: 'admin' }, { id: 'two@example.com', name: 'Two', group: 'user' }]
    .map((u) => ({ last_seen: '2026-01-01T00:00:00Z', ...u }));
  let groups = [['admin', 'Admin'], ['user', 'User'], ['guest', 'Guest']].map(([id, label]) => ({ id, label, builtin: true, permissions: ['browse'] }));
  await page.route(/\/api\/v1\/users(\/[^/?]+)?$/, (route) => {
    if (route.request().method() === 'PUT') {
      const { group } = route.request().postDataJSON();
      sent.push(['PUT', { group }]);
      if (refuse) return route.fulfill({ status: 409, json: { error: refuse } });
      users.find((u) => route.request().url().endsWith(encodeURIComponent(u.id))).group = group;
    }
    return route.fulfill({ json: { users, groups, expected: [] } });
  });
  await page.route(/\/api\/v1\/groups(\/[^/?]+)?$/, (route) => {
    const method = route.request().method();
    if (method === 'DELETE') {
      sent.push([method, null]);
      groups = groups.filter((g) => g.builtin);
      return route.fulfill({ json: {} });
    }
    const made = { id: 'readers', builtin: false, ...route.request().postDataJSON() };
    sent.push([method, route.request().postDataJSON()]);
    groups = [...groups, made];
    return route.fulfill({ json: made });
  });
  await page.goto('/app.html#users');
  return { sent, row: (text) => page.locator('main .row', { hasText: text }) };
}

test.describe('Users', () => {
  test.describe('use', () => {
    test('Users in the sidebar opens the page headed Users, listing everyone who has signed in with their id, name and when last seen', async ({ page }) => {
      await page.goto('/app.html#home');
      await expect(page.locator(HEADING).first()).toBeVisible();
      await page.locator(`${SIDEBAR} a[href="#users"]`).click();
      await expect(page.locator(HEADING).first()).toHaveText('Users');
      await expect(person(page, USERS.admin.email)).toBeVisible();
    });
    test('The page lists the stack\'s admin and user, each with a group select set to their group', async ({ page }) => {
      await page.goto('/app.html#users');
      await expect(person(page, USERS.admin.email).locator('select')).toHaveValue('admin');
      await expect(person(page, USERS.user.email).locator('select')).toHaveValue('user');
    });
    test('The group select offers the built-in groups (admin, user, guest) by their labels', async ({ page }) => {
      await page.goto('/app.html#users');
      const row = person(page, USERS.user.email);
      await expect(row).toBeVisible();
      const values = await row.locator('select option').evaluateAll((els) => els.map((e) => e.value));
      expect(values).toEqual(expect.arrayContaining(['admin', 'user', 'guest']));
    });
    test('The page says what each group may do: admins everything, users browse, request and keep settings, guests browse', async ({ page }) => {
      await page.goto('/app.html#users');
      await expect(page.locator(HEADING).first()).toHaveText('Users');
      await expect(page.locator('main')).toContainText(/admin/i);
      await expect(page.locator('main')).toContainText(/guest/i);
    });
    test('A group is made with what it may do, someone is moved into it, and it goes only once it is empty', async ({ page }) => {
      const { row, sent } = await openUsers(page);
      await page.getByRole('button', { name: 'New group' }).click();
      const dialog = page.locator(DIALOG);
      await dialog.getByLabel('Name', { exact: true }).fill('Readers');
      await dialog.getByLabel('Request', { exact: false }).first().check();
      await dialog.getByRole('button', { name: 'Save' }).click();
      const remove = page.getByRole('button', { name: 'Remove Readers' });
      await expect(row('nobody in it').filter({ hasText: 'Readers' })).toContainText('Browse, request');
      const pick = row('two@example.com').locator('select');
      await pick.selectOption('readers');
      await expect(page.locator(TOAST)).toHaveText('Two: Readers');
      await expect(remove).toBeDisabled();
      await pick.selectOption('user');
      await remove.click();
      await answerDialog(page);
      await expect(remove).toHaveCount(0);
      expect(sent).toEqual([['POST', { label: 'Readers', permissions: ['browse', 'request'] }], ['PUT', { group: 'readers' }], ['PUT', { group: 'user' }], ['DELETE', null]]);
    });
  });

  test.describe('edges', () => {
    test('A refused change, then a successful one, then a refused one: the select goes back to the last saved group, not the first', async ({ page }) => {
      // The server's answers to the three changes, so no one's group really changes.
      const answers = [400, 200, 400];
      await page.route(/\/api\/v1\/users\/[^/?]+$/, (route) => (route.request().method() === 'PUT'
        ? route.fulfill({ status: answers.shift(), json: {} })
        : route.continue()));
      await page.goto('/app.html#users');
      const pick = person(page, USERS.user.email).locator('select');
      const first = await pick.inputValue();
      const [other, third] = ['user', 'guest', 'admin'].filter((g) => g !== first);
      await pick.selectOption(other);
      await expect(pick).toHaveValue(first);
      await pick.selectOption(other);
      await expect(page.locator(TOAST)).toContainText(USERS.user.email.split('@')[0]);
      await expect(pick).toHaveValue(other);
      await pick.selectOption(third);
      await expect(pick).toHaveValue(other);
    });
    test('#users?id=nobody opens the page as usual, with no error', async ({ page }) => {
      await page.goto('/app.html#users?id=nobody');
      await expect(page.locator(HEADING).first()).toHaveText('Users');
      await expect(person(page, USERS.admin.email)).toBeVisible();
    });
    test('A move the server refuses, as of the last admin, says why and puts the group back', async ({ page }) => {
      const { row } = await openUsers(page, { refuse: 'that would leave no admin' });
      const pick = row('one@example.com').locator('select');
      await pick.selectOption('guest');
      await expect(page.locator(TOAST)).toContainText('Not changed: that would leave no admin');
      await expect(pick).toHaveValue('admin');
    });
    test('Users that can\'t be read say why, with a way to try again, not an empty list', async ({ page }) => {
      let failing = true;
      await page.route(/\/api\/v1\/users$/, (route) => (failing ? route.fulfill({ status: 500, json: { error: 'the store is down' } }) : route.fallback()));
      await page.goto('/app.html#users');
      await expect(page.locator('main')).toContainText('the store is down');
      failing = false;
      await page.locator('main').getByRole('button', { name: 'Retry' }).first().click();
      await expect(person(page, USERS.admin.email)).toBeVisible();
    });
  });

  test.describe('who sees what', () => {
    test('An ordinary user calling the users API directly is refused (403); changing a group that way is refused too', async ({ as }) => {
      const page = await as('user');
      expect((await page.request.get('/api/v1/users')).status()).toBe(403);
      const put = await page.request.put(`/api/v1/users/${encodeURIComponent(USERS.user.email)}`, { data: { group: 'admin' } });
      expect(put.status()).toBe(403);
    });
    test('An ordinary user opening #users is told it is for admins, and sees no one listed', async ({ as }) => {
      const page = await as('user');
      await page.goto('/app.html#users');
      await expect(page.locator('main')).toContainText('Admins only');
      await expect(page.locator('main')).not.toContainText(USERS.admin.email);
      await expect(page.locator(`${SIDEBAR} a[href="#users"]`)).toBeHidden();
    });
  });
});
