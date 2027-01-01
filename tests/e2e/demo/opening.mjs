// What a visitor does in the static demo to open a title: its specs' and
// the plugin listings' pictures' steps alike.
import { expect } from '@playwright/test';

/** The panel of the title whose search row starts `row`, by the demo's own
 *  search. */
export async function find(page, row) {
  await page.goto('app.html?demo=1#home');
  await page.locator('#search-btn').click();
  await page.locator('#palette input').fill(row.split(' · ')[0]);
  await page.locator('#palette .palette-item:not(.palette-all)').filter({ hasText: row }).first().click();
  const panel = page.locator('#inspector');
  await expect(panel).toBeVisible();
  return panel;
}

/** That title opened by its button `verb`, with `credit` shown on it. */
export async function open(page, row, verb, credit) {
  const panel = await find(page, row);
  await expect(panel).toContainText(credit);
  await panel.getByRole('button', { name: verb, exact: true }).click();
  const overlay = page.locator('.viewer-overlay');
  await expect(overlay).toBeVisible();
  return overlay;
}

/** Where `media` is, in seconds; 0 while it's moving there. */
export const position = (media) => media.evaluate((m) => (m.seeking ? 0 : m.currentTime));

/** Plays `media` from `seconds`, and sees it go on from there. */
export async function playsFrom(media, seconds) {
  await media.evaluate((m) => { m.muted = true; return m.play(); });
  await media.evaluate((m, at) => { m.currentTime = at; }, seconds);
  await expect.poll(() => position(media)).toBeGreaterThan(seconds);
}
