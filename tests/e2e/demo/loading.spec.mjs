// What the browser tests take for "still loading" is what a person sees of
// it: a line shown, and not one put away once its screen has drawn.
import { test, expect } from '@playwright/test';
import { loadingIn, screen, settled } from '@palantarr/e2e';

test('a loading line counts while it shows, and not once it is put away', async ({ page }) => {
  await page.setContent('<p>Loading shelves…</p><p hidden>Loading calendar…</p><p>Loading bay 4</p>');
  await expect(loadingIn(page)).toHaveText(['Loading shelves…']);
  await page.evaluate(() => { document.querySelector('p').hidden = true; });
  await settled(page);
});

test('the calendar, drawn, has nothing loading', async ({ page }) => {
  await page.goto('app.html?demo=1#view?plugin=calendar&id=calendar');
  const calendar = await screen(page, 'palantarr-calendar');
  await expect(calendar.getByRole('cell').first()).toBeVisible();
  await expect(loadingIn(calendar)).toHaveCount(0);
});
