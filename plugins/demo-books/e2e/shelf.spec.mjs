// Demo books: the Book notes (demo) view (every book in the library with a note of your own), the By the same author (demo) item panel, and the Books wanted (demo) Home widget. Opened from the sidebar's Book notes (demo), a book's inspector, or Home.
import { test, expect, needsPlugin } from '@palantarr/e2e';

test.describe('Demo books', () => {
  test.describe('use', () => {
    test('Clicking Books wanted (demo) opens the books page', async ({ page, errors }) => {
      await needsPlugin(page, 'demo-books');
      await page.goto('/app.html#home');
      await page.locator('a.home-stat', { hasText: 'Books wanted (demo)' }).click();
      await expect(page).toHaveURL(/#view\?plugin=library&id=library&type=book$/);
      await expect(page.locator('main h1, main h2').first()).toBeVisible();
      errors.expectNone();
    });
  });
});
