// Setup: what the app asks when it first starts, a question a screen, in a browser with a stand-in for the app around it (device.stand-in.mjs).
// On a real device: tests/e2e/app.
import { test, expect } from '@palantarr/e2e';
import { AUTHORITY, SET_ASIDE, standInDevice } from './device.stand-in.mjs';
import { ADDRESS_LABEL, CODE, PROBLEM, SETUP, agreeTo, answer, atStep, chooseCopy, lookFor } from './setup.steps.mjs';
import { HEADING, SIDEBAR } from './shell.selectors.mjs';

/** Try again, on a problem's screen: the same again. */
const lookAgain = async (page) => {
  await answer(page, 'Try again');
  await atStep(page, "Its certificate isn't right");
};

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

  for (const width of [360, 1280]) {
    test(`A server that signs people in on its own page alone: said plainly, one button on, no error and nothing to try again (${width} px)`, async ({ page, baseURL }) => {
      await page.setViewportSize({ width, height: 800 });
      const { chosen, origin, host } = await firstStart(page, baseURL, { ownPage: () => true });
      await lookFor(page, host);
      await agreeTo(page, host);
      await atStep(page, 'Sign in on its own page');
      const step = page.locator(SETUP);
      await expect(step).toContainText('no copy can be kept on this device');
      await expect(page.locator(PROBLEM)).toHaveCount(0);
      await expect(page.getByRole('button', { name: 'Try again' })).toHaveCount(0);
      await expect(page.getByRole('button', { name: 'Go on' })).toBeFocused();
      // What its admin can do about it, folded away from everyone else.
      await expect(step.getByText('auth.external.appLogin')).toBeHidden();
      await step.getByText('For whoever runs the server').click();
      await expect(step.getByText('auth.external.appLogin')).toBeVisible();
      expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth), 'px past the screen').toBeLessThanOrEqual(0);
      // Closed and opened again, it asks again; then on, by keyboard.
      await page.reload();
      await atStep(page, 'Sign in on its own page');
      await expect(page.getByRole('button', { name: 'Go on' })).toBeFocused();
      await page.keyboard.press('Enter');
      await atStep(page, 'All set');
      expect(chosen).toEqual([{ mode: 'client', server: origin, keep_copy: false }]);
    });
  }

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

  test.describe('A server whose certificate this device doesn\'t trust', () => {
    /** One its owner signed, and the one it's renewed by. */
    const certificate = (host, print) => ({ host, name: host, issuer: AUTHORITY.name, expires: '2030-01-02T00:00:00Z', sha256: print.repeat(32) });

    test('Its authority given under Advanced: shown before the yes, kept with the server, and what is none is refused in words', async ({ page, baseURL }) => {
      const { origin, host } = new URL(baseURL);
      const { chosen } = await firstStart(page, baseURL, { waits: 0, shows: () => certificate(host, 'b2') });
      await answer(page, 'Connect to a server');
      await page.getByLabel(ADDRESS_LABEL).fill(host);
      await page.locator(SETUP).getByText('Advanced').click();
      await answer(page, 'It has a certificate of its own');
      await atStep(page, 'Trust its own certificate?');
      await answer(page, "Give its authority's certificate");
      await page.getByLabel("The authority's certificate").fill('a shopping list');
      await answer(page, 'Read it');
      await expect(page.locator(PROBLEM)).toContainText("there's no certificate in that");
      await page.locator('input[type=file]').setInputFiles({ name: 'ca.crt', mimeType: 'application/octet-stream', buffer: Buffer.from('-----BEGIN CERTIFICATE-----') });
      await expect(page.locator('.setup-certificate')).toContainText('Example Home Authority');
      await expect(page.locator('.setup-certificate')).toContainText('A1:A1:A1');
      await expect(page.locator(PROBLEM)).toContainText('can pose as');
      await answer(page, 'Trust this authority');
      await agreeTo(page, host);
      await chooseCopy(page, false);
      expect(chosen).toEqual([{ mode: 'client', server: origin.replace('http:', 'https:'), keep_copy: false, trust: { authority: AUTHORITY.pem } }]);
    });

    test('Exactly the one shown, after a warning; when it changes, setup says so and asks again', async ({ page, baseURL }) => {
      let print = 'b2';
      const { host } = new URL(baseURL);
      await firstStart(page, baseURL, { waits: 0, shows: () => certificate(host, print) });
      const trustIt = async () => {
        await answer(page, 'Trust it another way');
        await answer(page, 'Trust exactly the one it shows');
        await expect(page.locator(PROBLEM)).toContainText('Compare the SHA-256');
        await expect(page.getByRole('button', { name: "No, don't trust it" })).toBeFocused();
        await answer(page, 'Yes, it is the same');
      };
      await lookFor(page, host);
      await atStep(page, "Its certificate isn't right");
      await expect(page.locator('.setup-certificate')).toContainText('B2:B2:B2');
      await trustIt();
      await atStep(page, 'Is this your server?');
      await answer(page, 'No, change it');
      print = 'c3';
      await answer(page, 'Next');
      await atStep(page, 'Its certificate changed');
      await expect(page.locator('.setup-certificate')).toContainText('C3:C3:C3');
      await trustIt();
      await atStep(page, 'Is this your server?');
    });

    test('Nothing checked only after a yes, and marked from then on; checking again takes the mark away', async ({ page, baseURL }) => {
      const { host } = new URL(baseURL);
      await firstStart(page, baseURL, { waits: 0, shows: () => certificate(host, 'b2') });
      const mark = page.locator('.notice.unchecked');
      await lookFor(page, host);
      await answer(page, 'Trust it another way');
      await answer(page, 'Check nothing');
      await expect(page.locator(PROBLEM)).toContainText('can then pose as it');
      await expect(page.getByRole('button', { name: 'No, keep checking' })).toBeFocused();
      await answer(page, 'Yes, check nothing');
      await atStep(page, 'Is this your server?');
      await expect(mark).toContainText("isn't checked");
      await answer(page, 'No, change it');
      await page.locator(SETUP).getByText('Advanced').click();
      await answer(page, 'It has a certificate of its own');
      await answer(page, 'Check it as this device does');
      await atStep(page, "Its certificate isn't right");
      await lookAgain(page);
      await answer(page, 'Trust it another way');
      await answer(page, 'Check nothing');
      await answer(page, 'Yes, check nothing');
      await agreeTo(page, host);
      await chooseCopy(page, false);
      await expect(mark).toContainText("isn't checked");
    });

    test("The server's own page is marked too, on any screen, until the app opens it checked", async ({ page, baseURL }) => {
      await page.addInitScript(() => { window.__PALANTARR_SHELL__ = { home: 'https://tauri.localhost/app.html' }; });
      const mark = page.locator('#unchecked-mark');
      for (const width of [360, 700, 1280]) {
        await page.setViewportSize({ width, height: 800 });
        await page.goto('/app.html?unchecked=on');
        await expect(mark).toBeVisible();
        await expect(mark).toContainText(`Certificate not checked: ${new URL(baseURL).host}`);
        await page.goto('/app.html#plugins');
        await expect(mark).toBeVisible();
      }
      await page.goto('/app.html?unchecked=off');
      await expect(page).not.toHaveURL(/unchecked/);
      await expect(mark).toHaveCount(0);

      // On a phone the window has a bar of its own, over any page.
      await page.addInitScript(() => { window.__PALANTARR_SHELL__.marks = true; });
      await page.goto('/app.html?unchecked=on');
      await expect(page).not.toHaveURL(/unchecked/);
      await expect(mark).toHaveCount(0);
    });
  });
});
