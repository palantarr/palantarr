// What a session is checked by (docs/developing/plugins/sessions.md): the
// app's player in its frame, its picture and its Options, whatever plugin runs
// it.
import { expect } from '@playwright/test';

/** The app's session player in a viewer's `frame`: it, its stage and its
 *  picture. */
export function sessionPlayer(frame) {
  const player = frame.locator('palantarr-session-player');
  return { player, stage: player.getByRole('application'), canvas: player.locator('canvas') };
}

/** Waits until the picture is there, `size` (`1920×1080`) large. */
export const connected = (player, size, timeout) => expect(player.getByRole('status')).toHaveText(`Connected · ${size}`, { timeout });

/** What Options offers now, its menu closed again. */
export async function offered(page, player) {
  await player.getByRole('button', { name: 'Options' }).click();
  const text = await player.getByRole('menu').innerText();
  await page.keyboard.press('Escape');
  return text;
}

/** Chooses `name` in Options. */
export async function choose(player, name) {
  await player.getByRole('button', { name: 'Options' }).click();
  await player.getByRole('menu').getByText(name, { exact: true }).click();
}

/** The picture in little, each value 0 to 255: `[r, g, b, a, ..]`. */
const little = (canvas) => canvas.evaluate((c) => {
  const small = new OffscreenCanvas(64, 36).getContext('2d');
  small.drawImage(c, 0, 0, 64, 36);
  return [...small.getImageData(0, 0, 64, 36).data];
});

/** How much of the picture differs between `a` and `b`, 0 to 1. */
const differs = (a, b) => a.filter((v, i) => i % 4 === 0 && [0, 1, 2].some((c) => Math.abs(a[i + c] - b[i + c]) > 24)).length / (a.length / 4);

/** Waits until the picture has changed by `part` from what it is now, once `act` is done. */
export async function changes(canvas, part, act) {
  const before = await little(canvas);
  await act();
  await expect.poll(async () => differs(before, await little(canvas)), { timeout: 15_000 }).toBeGreaterThan(part);
}

/** Waits until the picture has stayed as it is for a second. */
export async function still(canvas) {
  let last = await little(canvas);
  await expect.poll(async () => {
    const now = await little(canvas);
    const moved = differs(last, now);
    last = now;
    return moved;
  }, { timeout: 15_000, intervals: [1000] }).toBeLessThan(0.002);
}
