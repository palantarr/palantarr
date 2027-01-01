// Dolphin integration: a GameCube game played in the app's session player, opened by Launch on a title that is one.
import { test, expect, changes, choose, closeSession, offered } from '@palantarr/e2e';
import { SESSIONS, connected, game, open } from './game.selectors.mjs';

test.describe('Dolphin integration', () => {
  // A game is heavy: one at a time.
  test.describe.configure({ mode: 'serial', timeout: 180_000 });

  test('A game plays by the keyboard, and a moment saved is there the next time', async ({ page }) => {
    const row = await game(page);
    const { overlay, frame, player, stage, canvas } = await open(page, row);
    await connected(frame);
    await stage.focus();
    await changes(canvas, 0.005, () => page.keyboard.press('KeyX', { delay: 150 }));
    await expect(player.getByRole('button', { name: /Turn sound on|Mute/ })).toBeVisible();
    await choose(player, 'Save slot 1');
    await expect.poll(() => offered(page, player), { timeout: 30_000 }).toMatch(/Load slot 1/);
    await closeSession(page, overlay, SESSIONS);

    const again = await open(page, row);
    await connected(again.frame);
    expect(await offered(page, again.player)).toMatch(/Load slot 1/);
    await closeSession(page, again.overlay, SESSIONS);
  });

  test('A game open already says so where it\'s opened again', async ({ page, context }) => {
    const row = await game(page);
    const { overlay, frame, player } = await open(page, row);
    await connected(frame);
    const elsewhere = await open(await context.newPage(), row);
    await expect(elsewhere.player.getByText(/playing this game already/)).toBeVisible({ timeout: 30_000 });
    await closeSession(page, overlay, SESSIONS);
  });
});
