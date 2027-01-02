// A device keeping a copy of its server, signed out of it: said, and signed
// in again by keys alone. The app around it is a stand-in
// (device.stand-in.mjs), the copy's own server the stack.
import { test, expect } from '@palantarr/e2e';
import { standInDevice } from './device.stand-in.mjs';
import { CODE, SETUP, agreeTo, answer, atStep, chooseCopy, lookFor } from './setup.steps.mjs';
import { HEADING, SETTINGS_BUTTON } from './shell.selectors.mjs';

const BADGE = '#mode-badge';
const NOT_OPENED = '#not-opened';

/** What the app says when nothing here opened the page (desktop/src/browser.rs). */
const nothingOpened = (page) => page.evaluate(() => dispatchEvent(new CustomEvent('palantarr:not-opened', { detail: 'https://login.example.com/device?code=WDJB-MJHT' })));

/** Whether what `a` shows and what `b` shows overlap. */
async function overlap(a, b) {
  const [p, q] = [await a.boundingBox(), await b.boundingBox()];
  return p.x < q.x + q.width && q.x < p.x + p.width && p.y < q.y + q.height && q.y < p.y + p.height;
}

/** Set up as a copy, whose server says it's signed out until it signs in
 *  again. */
async function signedOutCopy(page, baseURL, options) {
  const { origin, host } = new URL(baseURL);
  await standInDevice(page, origin, options);
  let signedOut = false;
  const status = () => ({ following: origin, pending: 2, last_synced: new Date().toISOString(), sign_in: signedOut, error: null, refused_places: [] });
  await page.route('**/api/v1/sync/status', (route) => route.fulfill({ json: status() }));
  await page.route('**/api/v1/sync/now', (route) => { signedOut = false; return route.fulfill({ json: status() }); });
  await page.goto('/app.html');
  await lookFor(page, host);
  await agreeTo(page, host);
  await chooseCopy(page, true);
  signedOut = true;
  await answer(page, 'Open it');
  await expect(page.locator(HEADING).first()).toHaveText('Home');
}

test.describe('A copy', () => {
  test('A page nothing opened is said under the button, not over the code, closed by keys, and gone with the step; the phone\'s code is reached by arrows', async ({ page, baseURL }) => {
    const { origin, host } = new URL(baseURL);
    await standInDevice(page, origin, { waits: 1000 });
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto('/app.html');
    await lookFor(page, host);
    await agreeTo(page, host);
    await atStep(page, 'Sign in');
    await expect(page.getByRole('button', { name: 'Open the page' })).toBeFocused();
    await page.keyboard.press('ArrowDown');
    await expect(page.locator('summary')).toBeFocused();
    await page.keyboard.press('ArrowUp');

    await nothingOpened(page);
    const said = page.locator(NOT_OPENED);
    await expect(said).toBeInViewport({ ratio: 1 });
    expect(await overlap(said, page.locator(CODE))).toBe(false);
    await page.keyboard.press('ArrowDown');
    await expect(said.getByRole('button', { name: 'Close' })).toBeFocused();
    await page.keyboard.press('Enter');
    await expect(said).toHaveCount(0);

    await page.getByRole('button', { name: 'Open the page' }).focus();
    await nothingOpened(page);
    await expect(said).toBeVisible();
    await page.locator(SETUP).getByRole('button', { name: '‹ Back' }).click();
    await expect(said).toHaveCount(0);
  });

  test('Signed out: the badge says so from page to page without a flicker, and Sign in keeps the focus until it is done', async ({ page, baseURL }) => {
    await signedOutCopy(page, baseURL);
    const badge = page.locator(BADGE);
    await expect(badge).toHaveText('● A copy, signed out');
    await badge.evaluate((node) => {
      window.badgeSaid = [];
      new MutationObserver(() => window.badgeSaid.push(node.textContent)).observe(node, { childList: true, characterData: true, subtree: true });
    });
    await page.evaluate(() => { location.hash = '#doctor'; });
    await expect(page.locator(HEADING).first()).not.toHaveText('Home');
    await page.evaluate(() => { location.hash = '#home'; });
    await expect(page.locator(HEADING).first()).toHaveText('Home');
    expect(await page.evaluate(() => window.badgeSaid.filter((t) => t !== '● A copy, signed out'))).toEqual([]);

    await page.locator(SETTINGS_BUTTON).click();
    const signIn = page.getByRole('button', { name: 'Sign in', exact: true });
    await signIn.focus();
    await page.keyboard.press('Enter');
    await expect(page.getByRole('button', { name: 'Open the page' })).toBeFocused();
    await expect(page.getByRole('button', { name: 'Sync now' })).toBeFocused();
    await expect(badge).toHaveText('● A copy');
  });

  test('A server that no longer takes the app: what that means and its own page, not trying again', async ({ page, baseURL }) => {
    let ownPage = false;
    await signedOutCopy(page, baseURL, { ownPage: () => ownPage });
    ownPage = true;
    await page.locator(SETTINGS_BUTTON).click();
    await page.getByRole('button', { name: 'Sign in', exact: true }).click();
    const line = page.locator('.server-status', { hasText: 'no longer lets the app sign in' });
    await expect(line).toContainText("What's kept here stays");
    await expect(page.getByRole('button', { name: 'Try again' })).toHaveCount(0);
    await expect(page.getByRole('button', { name: /^Open .*'s page$/ })).toBeVisible();
    await expect(line.getByText('auth.external.appLogin')).toBeHidden();
    await line.getByText('For whoever runs the server').click();
    await expect(line.getByText('auth.external.appLogin')).toBeVisible();
  });
});
