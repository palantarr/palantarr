// Continue: Library's Home widget of what the user is partway through, each opening where they were. On Home by default.
import { test, expect, needsPlugin, screen } from '@palantarr/e2e';
import { CONTINUE, COVER, PAGE_API, SCREEN, shelvedPage } from './library.selectors.mjs';

/** Home with only Continue on it, its pages answered by `answer(route)`. */
async function openHome(page, answer = (route) => route.fulfill({ json: shelvedPage(route.request().url()) })) {
  const widgets = [{ id: 'w-1', plugin: 'library', widget: 'continue', x: 0, y: 0, w: 12, h: 5, parameters: {} }];
  await page.route('**/api/v1/settings', async (route) => {
    if (route.request().method() !== 'GET') return route.fulfill({ status: 204 });
    const res = await route.fetch();
    return route.fulfill({ response: res, json: { ...(await res.json()), home: { version: 1, widgets } } });
  });
  await page.route(PAGE_API, answer);
  await page.goto('/app.html#home');
  return screen(page, CONTINUE);
}

test.describe('Continue', () => {
  test.beforeEach(({ page }) => needsPlugin(page, 'library'));

  test('What the user is partway through is on Home, how far under each; See all is the shelf in the library', async ({ page }) => {
    const widget = await openHome(page);
    await expect(widget.locator(COVER)).toHaveCount(2);
    await expect(widget.locator(COVER).first()).toContainText('25%');
    await widget.getByRole('button', { name: 'See all: In progress' }).click();
    await expect(page).toHaveURL(/shelf=in_progress/);
    await expect((await screen(page, SCREEN)).locator(COVER)).toHaveCount(2);
  });

  test('Keyboard only: down from See all is on the first cover', async ({ page }) => {
    const widget = await openHome(page);
    await expect(widget.locator(COVER)).toHaveCount(2);
    await widget.getByRole('button', { name: 'See all: In progress' }).focus();
    await page.keyboard.press('ArrowDown');
    await expect(widget.locator(COVER).first()).toBeFocused();
  });

  test('What can\'t be read says so with a Retry, which reads it again', async ({ page }) => {
    let down = true;
    const widget = await openHome(page, (route) => (down
      ? route.fulfill({ status: 500, body: 'down' })
      : route.fulfill({ json: shelvedPage(route.request().url()) })));
    await expect(widget).toContainText("Couldn't load what you're partway through");
    down = false;
    await widget.getByRole('button', { name: 'Retry' }).click();
    await expect(widget.locator(COVER)).toHaveCount(2);
  });
});
