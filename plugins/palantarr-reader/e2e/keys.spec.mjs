// The reader's keys and the place it keeps, in a page of its own with the frame's own navigation
// (the stack's /lib/spatial.js) and a stand-in for its host: three pages,
// each an image. No plugin or book needed on the stack.
import { readFileSync } from 'node:fs';

import { test, expect } from '@palantarr/e2e';

// Wide, so it's shown one at a time, not two.
const PICTURE = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='4000' height='10'/%3E";
const PAGE = `<!DOCTYPE html><body><script type="module">
  import { bytes, el } from '/lib/el.js';
  import { startFrameNav } from '/lib/spatial.js';
  import * as book from '/reader/book.js';
  import '/reader/reader.js';
  const sent = window.sent = [];
  const reader = document.createElement('palantarr-reader');
  reader.palantarr = {
    el, bytes, fetchWithProgress: async (url) => (await fetch(url)).arrayBuffer(), context: {}, mediaType: 'comic', injectStyle() {}, toast() {},
    progressSaver: () => async (place) => { sent.push(place); }, itemProgress: async () => [],
    savedProgress: async () => ({ items: window.kept || [], saving: true }),
    viewerLoading: () => ({ node: el('div'), update() {} }),
    itemAssets: async () => ({ assets: [1, 2, 3].map((id) => ({ id, content_type: 'image/svg+xml' })) }),
    assetGrantUrl: async () => ({ url: "${PICTURE}" }), module: async () => book,
    failed: (what, err) => el('p', {}, what + ': ' + err.message),
  };
  startFrameNav(window, () => {});
  document.body.append(reader);
</script>`;

test.beforeEach(async ({ page }) => {
  for (const file of ['book.js', 'reader.js']) {
    const body = readFileSync(new URL(`../ui/${file}`, import.meta.url), 'utf8');
    await page.route(`**/reader/${file}`, (route) => route.fulfill({ contentType: 'text/javascript', body }));
  }
  await page.route('**/reader/', (route) => route.fulfill({ contentType: 'text/html', body: PAGE }));
  await page.goto('/reader/');
});

/** Which page is shown, as the toolbar says. */
const at = (page, n) => expect(page.locator('palantarr-reader span')).toHaveText(`Page ${n} / 3`);

test('Right and Left turn the page, a pad\'s too, the focus staying on it; Up reaches the toolbar, where they move along it', async ({ page }) => {
  const shown = page.getByRole('group', { name: 'Page' });
  await at(page, 1);
  await expect(shown).toBeFocused();
  await page.keyboard.press('ArrowRight');
  await at(page, 2);
  await expect(shown).toBeFocused();
  await page.evaluate(() => window.postMessage({ palantarrKey: 'ArrowRight' }, '*'));
  await at(page, 3);
  await expect(shown).toBeFocused();
  await page.keyboard.press('ArrowLeft');
  await at(page, 2);

  await page.keyboard.press('ArrowUp');
  await expect(page.locator('button:focus')).toHaveCount(1);
  const first = await page.locator('button:focus').textContent();
  await page.keyboard.press('ArrowRight');
  await expect(page.locator('button:focus')).toHaveCount(1);
  expect(await page.locator('button:focus').textContent()).not.toBe(first);
  await at(page, 2);
  await page.keyboard.press('ArrowDown');
  await expect(shown).toBeFocused();
});

test('A toolbar button clicked leaves the keys on the page', async ({ page }) => {
  await at(page, 1);
  await page.locator('palantarr-reader button').nth(1).click();
  await at(page, 2);
  await expect(page.getByRole('group', { name: 'Page' })).toBeFocused();
  await page.keyboard.press('ArrowRight');
  await at(page, 3);
});

test('It opens at the page last kept, and keeps each page gone to, the last as finished', async ({ page }) => {
  await page.addInitScript(() => { window.kept = [{ cursor: '1', position: 0.67, finished: false }]; });
  await page.reload();
  await at(page, 2);
  // Opening isn't going anywhere: another device's later place stands.
  expect(await page.evaluate(() => window.sent)).toEqual([]);
  await page.keyboard.press('ArrowRight');
  await at(page, 3);
  await expect.poll(() => page.evaluate(() => window.sent)).toEqual([{ finished: true, position: 1, cursor: '2' }]);
});
