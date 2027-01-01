// What the installed app does with a desktop's own: its window.
import { ORIGIN, expect, test } from '../app.mjs';
import { SETUP, answer, atStep } from '../../specs/setup.steps.mjs';
import { HEADING } from '../../specs/shell.selectors.mjs';

const title = (app) => async () => (await app.window()).title;

test('its window is called what the page in it is, a server\'s too', async ({ app }) => {
  await expect(app.page.locator(SETUP)).toBeVisible();
  await expect.poll(title(app)).toBe(await app.page.title());
  await app.setUpAs({ mode: 'client', server: ORIGIN, keep_copy: false });
  await expect(app.page.locator(HEADING).first()).toHaveText('Home');
  const said = await app.page.title();
  expect(said).not.toBe('');
  await expect.poll(title(app)).toBe(said);
});

test('on its own it serves itself, and closing its window ends it all', async ({ app }) => {
  await answer(app.page, 'Use this device on its own');
  await atStep(app.page, 'Use this device on its own?');
  await answer(app.page, 'Yes, use this device');
  const own = () => app.page.evaluate(async () => (await (await import('/lib/device.js')).readDevice()).local);
  await expect.poll(own, { message: 'its own server\'s address', timeout: 60_000 }).toMatch(/^http:\/\/127\.0\.0\.1:/);
  await answer(app.page, 'Open it');
  await expect(app.page.locator(HEADING).first()).toHaveText('Home');
  await app.stop();
  expect((await app.window()).running).toBe(false);
  await app.start();
  await expect(app.page.locator(HEADING).first()).toHaveText('Home');
  await expect(app.page.locator(SETUP)).toHaveCount(0);
});
