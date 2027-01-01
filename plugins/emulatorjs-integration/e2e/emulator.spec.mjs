// Emulator: emulatorjs-integration's viewer, a game in the browser with its on-screen pad and save states kept by the server, listed under Saves. Opened by Launch on a game.
import { test, expect, needsPlugin, openViewer, running } from '@palantarr/e2e';

import { approveCores, launch } from './emulator.selectors.mjs';

/** The app API's answers for save states, as the viewer stores and reads them. */
const SAVES = /\/api\/v1\/plugins\/emulatorjs-integration\/app\/saves\//;

/** A game whose ROM is of `kind`, in this stack's library, launched: the
 *  overlay and the viewer's frame once the game is running, its file had over
 *  a grant. Skipped where there's none. */
async function launchGame(page, kind = 'gameboy') {
  const res = await page.request.get('/api/v1/library/page?media_types=game&limit=25');
  expect(res.status()).toBe(200);
  const { rows = [] } = await res.json();
  const game = rows.find((r) => (r.asset_types || []).some((t) => t.includes(kind)));
  test.skip(!game, `no ${kind} game in this stack's library`);
  const grants = [];
  page.on('response', (r) => { if (r.url().includes('/api/v1/asset-grants/')) grants.push(r.status()); });
  const opened = await openViewer(page, game, 'Launch');
  await running(opened.frame);
  expect([200, 206]).toContain(grants[0]);
  return opened;
}

test.describe('Emulator', () => {
  test.beforeEach(async ({ page }) => {
    await needsPlugin(page, 'emulatorjs-integration');
    await approveCores(page);
  });

  test('Launch runs a library game over a grant URL; the on-screen pad is off on a desktop, shown by its toggle and pressed with the mouse', async ({ page }) => {
    const { overlay, frame } = await launchGame(page);
    // The on-screen pad: off on a desktop, shown by its toggle, and pressed
    // with the mouse (it listens for touches only), then hidden again.
    const controlsBtn = frame.getByRole('button', { name: 'On-screen controls' });
    const padButton = frame.locator('.ejs_virtualGamepad_button').first();
    await expect(controlsBtn).toHaveAttribute('aria-pressed', 'false');
    await expect(padButton).toBeHidden();
    await controlsBtn.click();
    await expect(controlsBtn).toHaveAttribute('aria-pressed', 'true');
    await expect(padButton).toBeVisible();
    await padButton.hover();
    await page.mouse.down();
    await expect(padButton).toHaveClass(/ejs_virtualGamepad_button_down/);
    await page.mouse.up();
    await expect(padButton).not.toHaveClass(/ejs_virtualGamepad_button_down/);
    await controlsBtn.click();
    await expect(controlsBtn).toHaveAttribute('aria-pressed', 'false');
    await expect(padButton).toBeHidden();

    await overlay.getByRole('button', { name: 'Close viewer' }).click();
    await expect(overlay).toBeHidden();
  });

  // Each kind of ROM it plays, by its core: a Game Boy's is above.
  for (const [name, kind] of [['Game Boy Color', 'gameboy-color'], ['Game Boy Advance', 'x-gba'], ['NES', 'x-nes'], ['Master System', 'x-sms'], ['Game Gear', 'x-gamegear']]) {
    test(`A ${name} game runs`, async ({ page }) => {
      const { frame } = await launchGame(page, kind);
      await expect(frame.getByRole('button', { name: 'Save State' })).toBeAttached({ timeout: 25000 });
      await expect(frame.getByText('Error downloading core')).toHaveCount(0);
      await page.waitForTimeout(3000);
      await page.screenshot({ path: test.info().outputPath(`${kind}.png`) });
    });
  }

  // A gamepad's Select and Start do the same: Playwright can't fake a pad,
  // so web/tests/spatial.test.mjs holds that chord.
  test('the game takes Esc pressed once; holding it closes the game', async ({ page }) => {
    const { overlay, frame } = await launch(page);
    await running(frame);
    const close = overlay.getByRole('button', { name: 'Close viewer' });
    await expect(close).toHaveText('Close (hold Esc)');
    await frame.locator('#ejs-player canvas').first().click();
    await page.keyboard.press('Escape');
    // Nothing to wait for: a single Esc would have closed it at once.
    await page.waitForTimeout(500);
    await expect(overlay).toBeVisible();
    // Held: each further keydown is a repeat, as a held key's are.
    await page.keyboard.down('Escape');
    for (let i = 0; i < 8 && await overlay.isVisible(); i++) {
      await page.waitForTimeout(200);
      await page.keyboard.down('Escape');
    }
    await page.keyboard.up('Escape');
    await expect(overlay).toBeHidden();
  });

  test('Save State keeps the game\'s state in its slot on the server, Load State reads it back, and Saves lists it', async ({ page }) => {
    const { overlay, frame } = await launch(page);
    await running(frame);
    const answered = (method) => page.waitForResponse((r) => SAVES.test(r.url()) && r.request().method() === method);
    await frame.locator('#ejs-player canvas').first().hover();
    const stored = answered('POST');
    await frame.getByRole('button', { name: 'Save State' }).click();
    const saved = await stored;
    expect(saved.status()).toBe(200);
    const answer = await saved.json();
    expect(answer.saved).toBe(true);
    expect(answer.copy, 'over the state it saw there: not kept twice').toBeUndefined();

    const read = answered('GET');
    await frame.locator('#ejs-player canvas').first().hover();
    await frame.getByRole('button', { name: 'Load State' }).click();
    const got = await read;
    expect(got.status()).toBe(200);
    const kept = await got.json();
    expect(kept.found).toBe(true);
    expect(kept.file.size, 'its bytes are a file kept for the user').toBeGreaterThan(0);

    await frame.getByRole('button', { name: 'Saves' }).click();
    await expect(frame.locator('.emulator-kept li').filter({ hasText: 'state, slot 1' })).toBeVisible();

    await overlay.getByRole('button', { name: 'Close viewer' }).click();
    await expect(overlay).toBeHidden();
  });
});
