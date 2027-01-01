// Setup: what the app asks when it first starts, a question a screen, in a browser with a stand-in for the app around it (device.stand-in.mjs).
// On a real device: tests/e2e/app.
import { test, expect } from '@palantarr/e2e';
import { SET_ASIDE, standInDevice } from './device.stand-in.mjs';
import { ADDRESS_LABEL, CODE, SETUP, agreeTo, answer, atStep, chooseCopy, lookFor } from './setup.steps.mjs';
import { HEADING, SIDEBAR } from './shell.selectors.mjs';

/** Opens the app on a device not set up: what it's asked to be, and the
 *  stack's address as a person says it. */
async function firstStart(page, baseURL, options) {
  const { origin, host } = new URL(baseURL);
  const { chosen } = await standInDevice(page, origin, options);
  await page.goto('/app.html');
  await atStep(page, /^Welcome to /);
  return { chosen, origin, host };
}

test.describe('Setup', () => {
  test('setup_opens_the_app: an address with no scheme, signed in, a copy kept, then the app itself', async ({ page, baseURL }) => {
    const { chosen, origin, host } = await firstStart(page, baseURL);
    await lookFor(page, host);
    await agreeTo(page, host);
    await atStep(page, 'Sign in');
    await expect(page.locator(CODE)).toHaveText('WDJB-MJHT');
    await chooseCopy(page, true);
    expect(chosen).toEqual([{ mode: 'client', server: origin, keep_copy: true }]);
    await answer(page, 'Open it');
    await expect(page.locator(HEADING).first()).toHaveText('Home');
    await expect(page.locator(SIDEBAR)).toBeVisible();
    await expect(page.locator(SETUP)).toHaveCount(0);
  });

  test('Another version\'s data: Try again starts it again, Begin again asks first, says where the old data went (inside a phone\'s screen), and opens', async ({ page, baseURL }) => {
    const refused = "This device's server didn't start: the data here was made by another version";
    const { chosen } = await standInDevice(page, new URL(baseURL).origin, { refused });
    await page.setViewportSize({ width: 360, height: 800 });
    await page.goto('/app.html');
    await atStep(page, "It didn't open");
    await expect(page.locator(SETUP)).toContainText(refused);
    await answer(page, 'Try again');
    await expect.poll(() => chosen).toEqual(['start']);
    await atStep(page, "It didn't open");

    await answer(page, 'Begin again');
    await atStep(page, 'Begin again?');
    await expect(page.locator(SETUP)).toContainText('not deleted');
    await expect(page.getByRole('button', { name: 'No, go back' })).toBeFocused();
    await answer(page, 'No, go back');
    await atStep(page, "It didn't open");
    expect(chosen).toEqual(['start']);

    await answer(page, 'Begin again');
    await answer(page, 'Yes, begin again');
    await atStep(page, 'Begun again');
    await expect(page.locator(SETUP)).toContainText(SET_ASIDE);
    const went = page.locator(SETUP).getByText(SET_ASIDE);
    expect(await went.evaluate((p) => p.scrollWidth - p.clientWidth), 'px of the path past its line').toBe(0);
    expect(chosen).toEqual(['start', 'begin-again']);
    await answer(page, 'Open it');
    await expect(page.locator(HEADING).first()).toHaveText('Home');
  });

  test('Without a copy, setup opens the server\'s own page', async ({ page, baseURL }) => {
    const { chosen, origin, host } = await firstStart(page, baseURL, { waits: 0 });
    await lookFor(page, host);
    await agreeTo(page, host);
    await chooseCopy(page, false);
    expect(chosen).toEqual([{ mode: 'client', server: origin, keep_copy: false }]);
    await answer(page, 'Open it');
    await expect(page.locator(HEADING).first()).toHaveText('Home');
    await expect(page.locator(SETUP)).toHaveCount(0);
  });

  test('An address where nothing answers says so and what to do, and Change the address keeps what was typed', async ({ page, baseURL }) => {
    await firstStart(page, baseURL);
    await lookFor(page, 'media.home.lan');
    await atStep(page, 'Nothing answered');
    await expect(page.locator(SETUP)).toContainText("media.home.lan didn't answer.");
    await expect(page.locator(SETUP)).toContainText('The server may be off');
    await answer(page, 'Change the address');
    await expect(page.getByLabel(ADDRESS_LABEL)).toHaveValue('media.home.lan');
  });

  test('Closed midway, setup goes on where it was; Back goes to the question before', async ({ page, baseURL }) => {
    const { host } = await firstStart(page, baseURL);
    await lookFor(page, host);
    await atStep(page, 'Is this your server?');
    await page.reload();
    await atStep(page, 'Is this your server?');
    await page.goBack();
    await atStep(page, "What's the server's address?");
    await answer(page, '‹ Back');
    await atStep(page, /^Welcome to /);
  });
});
