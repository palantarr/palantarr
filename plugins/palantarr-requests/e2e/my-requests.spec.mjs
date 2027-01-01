// My requests: the signed-in user's own requests only, with their status and Withdraw. Opened by the Requests frontend's second tab (or its unlisted view's URL).
import { test, expect, needsPlugin, openView, screen } from '@palantarr/e2e';
import { aRequest, fakeRequests } from './requests.fake.mjs';
import { ROW } from './requests.selectors.mjs';

const MY_SCREEN = 'palantarr-my-requests';

test.describe('My requests', () => {
  test.beforeEach(({ page }) => needsPlugin(page, 'palantarr-requests'));

  test.describe('use', () => {
    test('It has no tabs: no Following, Problems, Removals or Rules & Quotas', async ({ page }) => {
      await openView(page, 'palantarr-requests', 'mine');
      const view = await screen(page, MY_SCREEN);
      await expect(view).toBeVisible();
      for (const tab of [/^Following/, /^Problems/, /^Removals/, /^Rules & Quotas/]) {
        await expect(view.getByRole('button', { name: tab })).toHaveCount(0);
      }
    });
  });

  test('Each request says where it stands: how far a download is, and why one was declined', async ({ page }) => {
    await fakeRequests(page, { mine: [
      aRequest({ key: 'a', title: 'Lantern Hours', status: 'downloading', progress: 41.6 }),
      aRequest({ key: 'b', title: 'Tide Tables', status: 'declined', message: 'Already on the shelf' }),
    ] });
    await openView(page, 'palantarr-requests', 'mine');
    const view = await screen(page, MY_SCREEN);
    await expect(view.locator(ROW, { hasText: 'Lantern Hours' })).toContainText('Downloading 42%');
    await expect(view.locator(ROW, { hasText: 'Tide Tables' })).toContainText('Declined');
    await expect(view.locator(ROW, { hasText: 'Tide Tables' })).toContainText('Already on the shelf');
  });
  test('Withdraw, named for its title, withdraws once however fast it is pressed, and the request goes', async ({ page }) => {
    const mine = [aRequest()];
    const written = await fakeRequests(page, { mine, withdraw: () => { mine.length = 0; return {}; } });
    await openView(page, 'palantarr-requests', 'mine');
    const view = await screen(page, MY_SCREEN);
    await view.getByRole('button', { name: 'Withdraw Lantern Hours' }).evaluate((b) => { b.click(); b.click(); });
    await expect(view.locator(ROW)).toHaveCount(0);
    await expect(view.getByText('No requests')).toBeVisible();
    expect(written).toEqual([['withdraw', { key: 'k1' }]]);
  });

  test.describe('who sees what', () => {
    test('The admin sees only their own here too, without the waiting queue or Approve', async ({ page }) => {
      await openView(page, 'palantarr-requests', 'mine');
      const view = await screen(page, MY_SCREEN);
      await expect(view).toBeVisible();
      await expect(view.getByText('Waiting for approval')).toHaveCount(0);
      await expect(view.getByRole('button', { name: 'Approve' })).toHaveCount(0);
    });
  });
});
