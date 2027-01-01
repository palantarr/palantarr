// VLC integration: a disc played with its menus in the app's session player, opened by Play on a title that is one.
import { test, expect, changes, choose, closeSession, offered, still, withSessionsFull } from '@palantarr/e2e';
import { SESSIONS, connected, disc, open } from './disc.selectors.mjs';

test.describe('VLC integration', () => {
  // A disc is heavy: one at a time, and the test of too many last.
  test.describe.configure({ mode: 'serial', timeout: 90_000 });

  test('A disc\'s menu opens, plays its film, and opens its popup over it', async ({ page }) => {
    const { overlay, frame, player, stage, canvas } = await open(page, await disc(page));
    await connected(frame);
    await stage.focus();
    await changes(canvas, 0.2, () => page.keyboard.press('Enter'));
    // The film moves by itself.
    await changes(canvas, 0.05, async () => {});
    await changes(canvas, 0.05, () => page.keyboard.press('KeyP'));
    await expect(player.getByRole('button', { name: /Turn sound on|Mute/ })).toBeVisible();
    await closeSession(page, overlay, SESSIONS);
  });

  test('A film opens where it was left, with its sound, subtitles and chapters to choose, and its menu a choice away', async ({ page }) => {
    const row = await disc(page);
    const { overlay, frame, player, stage, canvas } = await open(page, row);
    await connected(frame);
    await stage.focus();
    await changes(canvas, 0.2, () => page.keyboard.press('Enter'));
    await expect.poll(() => offered(page, player), { timeout: 20_000 }).toMatch(/Sound[^]*Subtitles[^]*Off[^]*Chapters/);
    const kept = page.waitForResponse((r) => r.url().includes('/progress') && r.request().method() !== 'GET'
      && /disc:/.test(r.request().postData() || ''));
    await choose(player, 'Chapter 4');
    await kept;
    await page.waitForTimeout(3000);
    await closeSession(page, overlay, SESSIONS);

    const asked = page.waitForRequest((r) => r.url().endsWith(SESSIONS) && r.method() === 'POST');
    const again = await open(page, row);
    const { place } = (await asked).postDataJSON();
    expect(place).toMatchObject({ cursor: expect.stringMatching(/^disc:/), finished: false });
    expect(place.position, 'in the fourth chapter').toBeGreaterThan(0.2);
    await connected(again.frame);
    // The film, which moves by itself: its menu doesn't.
    await changes(again.canvas, 0.05, async () => {});
    await expect.poll(() => offered(page, again.player), { timeout: 20_000 }).toMatch(/Subtitles[^]*Chapters/);
    await choose(again.player, "The disc's menu");
    await expect(again.stage).toBeVisible();
    await still(again.canvas);
    await closeSession(page, again.overlay, SESSIONS);
  });

  test('With as many discs playing as may, the next says so', async ({ page }) => {
    const row = await disc(page);
    await withSessionsFull(page, SESSIONS, row, async () => {
      const { player } = await open(page, row);
      await expect(player.getByText(/playing already: close (it|one) first/)).toBeVisible();
    });
  });
});
