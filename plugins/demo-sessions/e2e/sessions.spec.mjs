// Demo sessions: the app's player for what a plugin runs (web/lib/session-player.js), its picture on the screen, input sent back, and how it ends. Opened by Launch on a Screens (demo) item.
import { test, expect, closeSession, needsPlugin, openViewer, running, withSessionsFull } from '@palantarr/e2e';
import { MEDIA_TYPE, PLAYER, PLUGIN, SMALL_TEXT, TEST_PICTURE } from './sessions.selectors.mjs';

const SESSIONS = `/api/v1/viewers/${PLUGIN}/screen/sessions`;

/** `screen` opened by Launch from the library: its overlay and frame. */
async function open(page, screen) {
  const res = await page.request.get(`/api/v1/library/page?media_types=${MEDIA_TYPE}&limit=25`);
  const { rows } = await res.json();
  return openViewer(page, rows.find((r) => r.id === screen.id), 'Launch');
}

/** `screen` launched: its overlay, frame, stage and what it says, once its
 *  picture is there. Closed at a test's end: left open, it keeps one of the
 *  few places from the next. */
async function launch(page, screen) {
  const { overlay, frame } = await open(page, screen);
  const player = frame.locator(PLAYER);
  const canvas = player.locator('canvas');
  await running(frame, 15_000);
  await expect(player.getByRole('status')).toHaveText(/^Connected · \d+×\d+$/);
  return { overlay, player, canvas, stage: player.getByRole('application') };
}

/** The picture now, as text to compare. */
const drawn = (canvas) => canvas.evaluate((c) => c.toDataURL());

/** The colour of the picture at (`x`, `y`), 0 to 1. */
const colour = (canvas, x, y) => canvas.evaluate((c, at) => (
  [...c.getContext('2d').getImageData(Math.round(at.x * (c.width - 1)), Math.round(at.y * (c.height - 1)), 1, 1).data].slice(0, 3)
), { x, y });

test.describe('Demo sessions', () => {
  test.beforeEach(({ page }) => needsPlugin(page, PLUGIN));

  test('The test picture moves, its sound is offered, and closing it ends the session', async ({ page }) => {
    const { overlay, player, canvas } = await launch(page, TEST_PICTURE);
    const before = await drawn(canvas);
    await expect.poll(() => drawn(canvas)).not.toBe(before);
    await expect(player.getByRole('button', { name: /Turn sound on|Mute/ })).toBeVisible();
    await closeSession(page, overlay, SESSIONS);
  });

  test('The page of text is as sharp as the screen, and says back keys and the pointer', async ({ page }) => {
    const { overlay, canvas, stage } = await launch(page, SMALL_TEXT);
    await expect.poll(() => canvas.evaluate((c) => {
      const box = c.getBoundingClientRect();
      return Math.abs(c.width - box.width * devicePixelRatio) <= 1 && Math.abs(c.height - box.height * devicePixelRatio) <= 1;
    }), 'a pixel of the page is one of the screen').toBe(true);
    await stage.focus();
    const before = await drawn(canvas);
    await page.keyboard.press('KeyA');
    await expect.poll(() => drawn(canvas)).not.toBe(before);
    // A red cross is drawn where the pointer is.
    const box = await canvas.boundingBox();
    await page.mouse.click(box.x + box.width * 0.75, box.y + box.height * 0.5);
    await expect.poll(async () => {
      const [r, g, b] = await colour(canvas, 0.75, 0.5);
      return r > 150 && g < 80 && b < 80;
    }).toBe(true);
    await closeSession(page, overlay, SESSIONS);
  });

  test('A session its plugin ends says why and starts again; a failed one says so, with Retry', async ({ page }) => {
    const { overlay, player, stage } = await launch(page, SMALL_TEXT);
    const connected = () => expect(player.getByRole('status')).toHaveText(/^Connected/);
    await stage.focus();
    await page.keyboard.press('KeyE');
    await expect(stage.getByText('E was pressed: the page is closed')).toBeVisible();
    await player.getByRole('button', { name: 'Start again' }).click();
    await connected();
    await stage.focus();
    await page.keyboard.press('KeyF');
    await expect(stage.getByText(/F was pressed/)).toBeVisible();
    await player.getByRole('button', { name: 'Retry' }).click();
    await connected();
    await closeSession(page, overlay, SESSIONS);
  });

  test('The page opens where it was left, offers its choices, takes a paste and gives its line to copy', async ({ page }) => {
    const kept = page.waitForResponse((r) => r.url().includes('/progress') && r.request().method() !== 'GET');
    const { overlay, player, canvas } = await launch(page, SMALL_TEXT);
    const choose = async (name) => {
      await player.getByRole('button', { name: 'Options' }).click();
      await player.getByRole('menu').getByText(name).click();
    };
    await choose('To the first line');
    await page.keyboard.press('ArrowDown');
    await choose('Dark');
    await expect.poll(async () => (await colour(canvas, 0, 0))[0], 'dark paper').toBeLessThan(60);
    const before = await drawn(canvas);
    await player.getByRole('button', { name: 'Send text' }).click();
    await player.getByRole('textbox', { name: 'Text to send' }).fill('from the test');
    await player.getByRole('button', { name: 'Send', exact: true }).click();
    await expect.poll(() => drawn(canvas)).not.toBe(before);
    await overlay.getByRole('button', { name: 'Close viewer' }).click();
    expect((await kept).ok()).toBe(true);
    await expect(overlay).toBeHidden();

    const asked = page.waitForRequest((r) => r.url().endsWith(SESSIONS) && r.method() === 'POST');
    const again = await launch(page, SMALL_TEXT);
    expect((await asked).postDataJSON().place).toMatchObject({ cursor: 'line:1', finished: false });
    await again.player.getByRole('button', { name: 'Copy text' }).click();
    await expect(page.getByText(/: Copied$/)).toBeVisible();
    await closeSession(page, again.overlay, SESSIONS);
  });

  test('In full screen the bar goes, and comes back at the bottom edge with its options', async ({ page }) => {
    const { overlay, player, canvas } = await launch(page, SMALL_TEXT);
    await player.getByRole('button', { name: 'Full screen' }).click();
    const leave = player.getByRole('button', { name: 'Exit full screen' });
    await expect(leave).toBeVisible();
    const { width, height } = page.viewportSize();
    await page.mouse.move(width / 2, height / 2);
    await expect(leave, 'left alone, it goes').toBeHidden({ timeout: 10_000 });
    await page.mouse.move(width / 2, height - 5);
    await player.getByRole('button', { name: 'Options' }).click();
    await player.getByRole('menu').getByText('Dark').click();
    await expect.poll(async () => (await colour(canvas, 0, 0))[0], 'dark paper').toBeLessThan(60);

    // What the app says is seen over it: more text than a session takes.
    await player.getByRole('button', { name: 'Send text' }).click();
    await player.getByRole('textbox', { name: 'Text to send' }).fill('a'.repeat(100_000));
    await player.getByRole('button', { name: 'Send', exact: true }).click();
    const said = page.getByText(/Not sent: that's/);
    await expect(said).toBeVisible();
    const clip = await said.boundingBox();
    const shown = await page.screenshot({ clip });
    await expect(said).toBeHidden();
    expect(shown.equals(await page.screenshot({ clip })), 'the error is seen').toBe(false);
    await page.mouse.move(width / 2, height - 5);
    await leave.click();
    await expect(player.getByRole('button', { name: 'Full screen', exact: true })).toBeVisible();
    await closeSession(page, overlay, SESSIONS);
  });

  test('With as many running as may, the next says so', async ({ page }) => {
    const item = { plugin: PLUGIN, media_type: MEDIA_TYPE, id: SMALL_TEXT.id };
    await withSessionsFull(page, SESSIONS, item, async () => {
      const { frame } = await open(page, SMALL_TEXT);
      await expect(frame.locator(PLAYER).getByText(/demo sessions are open: close one first/)).toBeVisible();
    });
  });

  test('The player\'s frame reaches nothing of the app but its stream', async ({ page }) => {
    const { overlay, player } = await launch(page, SMALL_TEXT);
    const reached = await player.evaluate(async (_, origin) => {
      try { await fetch(`${origin}/healthz`, { mode: 'no-cors' }); return true; } catch { return false; }
    }, new URL(page.url()).origin);
    expect(reached).toBe(false);
    await closeSession(page, overlay, SESSIONS);
  });
});
