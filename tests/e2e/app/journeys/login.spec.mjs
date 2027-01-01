// The installed app's journeys with a server behind a login (Compose's
// overlay, its own Dex), signed in to as someone invited.
import { USERS } from '@palantarr/e2e';

import { ORIGIN, SERVER, expect, test } from '../app.mjs';
import { CODE, PROFILE_BRAND, SETUP, agreeTo, answer, atStep, chooseCopy, lookFor } from '../../specs/setup.steps.mjs';
import { HEADING } from '../../specs/shell.selectors.mjs';
import { openBooks } from '../steps.mjs';

/** Fills in the login's form on `page`, as `who`. */
async function signIn(page, who) {
  await page.locator('input[name="login"]').fill(USERS[who].email);
  await page.locator('input[name="password"]').fill(USERS[who].password);
  await page.locator('button[type="submit"]').click();
}

/** The reader's ready-made frontend, enabled by the admin: its slug. */
async function reading(page) {
  await page.goto('/app.html#home');
  await signIn(page, 'admin');
  await expect(page.locator(HEADING).first()).toBeVisible();
  const made = await page.request.post('/api/v1/frontends/premade/palantarr-reader/reading', { data: { clone: false } });
  expect(made.ok()).toBe(true);
  return (await made.json()).slug;
}

test('setup signs in with a code approved in another browser, and opens the app', async ({ app, page: other }) => {
  const { page } = app;
  await lookFor(page, SERVER);
  await agreeTo(page, SERVER);
  await atStep(page, 'Sign in');
  const code = await page.locator(CODE).innerText();
  await test.step('approved in the other browser', async () => {
    await other.goto(`${ORIGIN}/dex/device`);
    await other.locator('input[name="user_code"]').fill(code);
    await other.locator('button[type="submit"]').click();
    await signIn(other, 'user');
  });
  await test.step('the app sees it is', () => atStep(page, 'Keep a copy on this device?'));
  await chooseCopy(page, true);
  await answer(page, 'Open it');
  await expect(page.locator(HEADING).first()).toHaveText('Home');
  await expect(page.locator(SETUP)).toHaveCount(0);
  await openBooks(page);
});

test('an_invite_opens_its_profile, signed in on the server\'s own page', async ({ app, page: admin }) => {
  const { page } = app;
  const slug = await reading(admin);
  await lookFor(page, `${ORIGIN}/invite/${slug}`);
  await agreeTo(page, SERVER, slug);
  await atStep(page, 'Sign in');
  // Without a copy the app needs no login of its own: the page asks.
  await app.setUpAs({ mode: 'client', server: ORIGIN, keep_copy: false, profile: slug });
  await signIn(app.page, 'user');
  await expect(app.page.locator(PROFILE_BRAND)).toBeVisible();
  // And from the next start, still signed in, though closed soon after.
  await app.restart();
  await expect(app.page.locator(PROFILE_BRAND)).toBeVisible();
  await expect(app.page).toHaveURL(new RegExp(`#f/${slug}$`));
});
