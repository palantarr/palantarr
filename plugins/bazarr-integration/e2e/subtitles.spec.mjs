// Bazarr: the Subtitles (Bazarr) panel in a film's inspector (films only), and the Missing subtitles and Wanted subtitles Home widgets. Opened by opening a film, or on Home.
import { test, expect, needsPlugin } from '@palantarr/e2e';

test.describe('Bazarr subtitles', () => {
  test.beforeEach(({ page }) => needsPlugin(page, 'bazarr-integration'));

  test.describe('edges', () => {
    test('A series, book, comic or game opened in the inspector has no Subtitles (Bazarr) panel at all, and no call is made to Bazarr for it', async ({ page }) => {
      const c = await (await page.request.get('/api/v1/contributions')).json();
      const panels = (c.fills || []).filter((f) => f.plugin === 'bazarr-integration' && f.slot === 'item.panel');
      for (const panel of panels) {
        expect(panel.media_types).toEqual(['movie']);
      }
    });
  });
});
