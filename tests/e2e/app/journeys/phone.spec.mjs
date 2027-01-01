// What the installed app does with a phone's own: its status bar, night
// mode, lock screen and other apps' windows. With a server that has no login.
import { ORIGIN, expect, test } from '../app.mjs';
import { PANEL_HEAD, VIEWER_HEAD, belowStatusBar, closeReader, openBook, openBooks, play, read } from '../steps.mjs';

test('the status bar covers no head: a title\'s panel, its viewer', async ({ app }) => {
  await app.setUpAs({ mode: 'client', server: ORIGIN, keep_copy: true });
  const panel = await openBook(app.page, await openBooks(app.page));
  await belowStatusBar(app.page, PANEL_HEAD);
  await read(app.page, panel);
  await belowStatusBar(app.page, VIEWER_HEAD);
});

test('the app is dark when the phone is, and as it changes', async ({ app }) => {
  const dark = () => app.page.evaluate(() => getComputedStyle(document.documentElement).colorScheme === 'dark');
  await expect.poll(dark, { message: 'dark by day' }).toBe(false);
  await app.night(true);
  await expect.poll(dark, { message: 'dark as night mode goes on' }).toBe(true);
  await app.restart();
  await expect.poll(dark, { message: 'dark from the start' }).toBe(true);
});

test('a_title_goes_on_being_saved_with_the_phone_locked', async ({ app, server }) => {
  test.slow();
  await app.setUpAs({ mode: 'client', server: ORIGIN, keep_copy: true });
  const panel = await openBook(app.page, await openBooks(app.page));
  expect(await app.keptRunning(), 'with nothing to do').toBe(false);
  server.hold('/keep/');
  await panel.getByRole('button', { name: 'Keep offline' }).click();
  await expect.poll(server.held, { message: 'its file, asked for' }).toBeGreaterThan(0);
  await expect.poll(() => app.keptRunning(), { message: 'the service, while it saves' }).toBe(true);
  await app.lock();
  // Longer than Android leaves an app out of sight running (10 s).
  await new Promise((resolve) => { setTimeout(resolve, 20_000); });
  expect(await app.keptRunning(), 'with the phone locked').toBe(true);
  server.release();
  await expect.poll(() => app.keptRunning(), { message: 'the service, once it\'s saved, still locked', timeout: 30_000 }).toBe(false);
  await app.unlock();
  await expect(panel).toContainText(/Kept offline, /);
});

test('a recording plays on with the phone locked, and the lock screen works it', async ({ app }) => {
  test.slow();
  await app.setUpAs({ mode: 'client', server: ORIGIN, keep_copy: true });
  const media = await play(app.page, 'music', 'Night Signal');
  await expect.poll(() => app.lockScreen(), { message: 'the lock screen, playing' }).toMatch(/PLAYING/);
  expect(await app.lockScreen()).toContain('Night Signal');
  const before = await media.evaluate((m) => m.currentTime);
  await app.lock();
  // Longer than Android leaves an app out of sight running (10 s).
  await new Promise((resolve) => { setTimeout(resolve, 20_000); });
  expect(await app.keptRunning(), 'with the phone locked').toBe(true);
  expect(await media.evaluate((m) => m.currentTime), 'how far it is').toBeGreaterThan(before + 15);
  // A headset's key, as Android sends it on.
  await app.shell('cmd media_session dispatch pause');
  await expect.poll(() => media.evaluate((m) => m.paused), { message: 'paused by the key' }).toBe(true);
  await expect.poll(() => app.lockScreen()).toMatch(/PAUSED/);
  await app.shell('cmd media_session dispatch play');
  await expect.poll(() => media.evaluate((m) => m.paused), { message: 'played by the key' }).toBe(false);
  await app.unlock();
  await closeReader(app.page);
  await expect.poll(() => app.keptRunning(), { message: 'the service, once it\'s closed' }).toBe(false);
});

test('a film pops out over the phone\'s other apps, and comes back', async ({ app }) => {
  test.slow();
  await app.setUpAs({ mode: 'client', server: ORIGIN, keep_copy: true });
  const media = await play(app.page, 'movie', 'Orbit Line');
  await media.evaluate((m) => { m.loop = true; });
  await app.page.frameLocator('.viewer-overlay iframe').getByRole('button', { name: 'Pop out' }).click();
  await expect.poll(() => app.poppedOut(), { message: 'popped out' }).toBe(true);
  expect(await media.evaluate((m) => m.paused), 'and still playing').toBe(false);
  await app.unlock();
  await expect.poll(() => app.poppedOut(), { message: 'back in the app' }).toBe(false);
  await expect.poll(() => media.evaluate((m) => !!m.ownerDocument.fullscreenElement), { message: 'filling the screen' }).toBe(false);

  await test.step('and plays on with the phone locked', async () => {
    await media.evaluate((m) => { m.wraps = 0; m.addEventListener('seeked', () => { m.wraps += 1; }); return m.play(); });
    await app.lock();
    // Longer than Android leaves an app out of sight running (10 s), and than the film.
    await new Promise((resolve) => { setTimeout(resolve, 20_000); });
    expect(await media.evaluate((m) => m.paused), 'paused').toBe(false);
    expect(await media.evaluate((m) => m.wraps), 'times begun again').toBeGreaterThan(0);
    await app.unlock();
  });
});
