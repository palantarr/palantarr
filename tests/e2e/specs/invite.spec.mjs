// Invites: the link and code an admin gives (Settings > Custom frontends > Invite…), its page (/invite/<frontend>, open without signing in), and the app taking it.
import { test, expect, USERS } from '@palantarr/e2e';
import { standInDevice } from './device.stand-in.mjs';
import { PROFILE_BRAND, SETUP, agreeTo, answer, atStep, chooseCopy, lookFor } from './setup.steps.mjs';
import { SETTINGS_BUTTON } from './shell.selectors.mjs';

/** A frontend to invite someone to, for as long as `use` takes. */
async function invited(page, use) {
  const slug = `invite-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`;
  const made = await page.request.post('/api/v1/frontends', {
    data: { slug, name: 'Probe reading', enabled: true, allowed_groups: [], views: [], widgets: [], branding: { app_name: 'Probe reading' } },
  });
  expect(made.status()).toBe(201);
  try {
    await use(slug);
  } finally {
    await page.request.delete(`/api/v1/frontends/${slug}`);
  }
}

test.describe('Invites', () => {
  test('Invite… gives an admin the link and its code, and says who may be expected', async ({ page, baseURL }) => {
    await invited(page, async (slug) => {
      await page.goto('/app.html#home');
      await page.locator(SETTINGS_BUTTON).click();
      const settings = page.getByRole('dialog', { name: 'Settings' });
      const row = settings.locator('.row').filter({ hasText: `/f/${slug}` });
      await row.getByRole('button', { name: 'Invite…' }).click();
      const invite = page.locator('.settings-modal').filter({ hasText: 'Invite to Probe reading' });
      await expect(invite.locator('.invite-link')).toHaveText(`${new URL(baseURL).origin}/invite/${slug}`);
      await expect(invite.getByRole('img', { name: 'The invite to Probe reading, to scan with the app' })).toBeVisible();
      await expect(invite.getByLabel('The email they sign in with')).toBeVisible();
    });
  });

  test('Signed out, the invite\'s page opens: the server, the code, and the way in, which asks to sign in', async ({ browser, baseURL }) => {
    const { host, origin } = new URL(baseURL);
    const context = await browser.newContext({ storageState: { cookies: [], origins: [] } });
    try {
      const page = await context.newPage();
      await page.goto(`${origin}/invite/reading`);
      await expect(page.getByRole('heading', { level: 1 })).toHaveText("You're invited to palantarr");
      await expect(page.locator('#server')).toHaveText(host);
      await expect(page.getByRole('img', { name: 'This invite, to scan with the app' })).toBeVisible();
      await page.getByRole('link', { name: 'Open it in this browser' }).click();
      await expect(page.locator('input[name="password"]')).toBeVisible();
    } finally {
      await context.close();
    }
  });

  test('Signed in from an invite\'s page, they land on its profile', async ({ page, browser, baseURL }) => {
    await invited(page, async (slug) => {
      const context = await browser.newContext({ storageState: { cookies: [], origins: [] } });
      try {
        const invitee = await context.newPage();
        await invitee.goto(`${new URL(baseURL).origin}/invite/${slug}`);
        await invitee.getByRole('link', { name: 'Open it in this browser' }).click();
        await invitee.locator('input[name="login"]').fill(USERS.user.email);
        await invitee.locator('input[name="password"]').fill(USERS.user.password);
        await invitee.locator('button[type="submit"]').click();
        await expect(invitee.locator('main')).toBeVisible();
        await expect(invitee.locator(PROFILE_BRAND)).toHaveText('Probe reading');
      } finally {
        await context.close();
      }
    });
  });

  test('an_invite_opens_its_profile: pasted into the app\'s setup, it finds the server and opens there', async ({ page, baseURL }) => {
    const { host, origin } = new URL(baseURL);
    await invited(page, async (slug) => {
      const { chosen } = await standInDevice(page, origin, { waits: 0 });
      await page.goto('/app.html');
      await atStep(page, /^Welcome to /);
      await lookFor(page, `${origin}/invite/${slug}`);
      await agreeTo(page, host, slug);
      await chooseCopy(page, true);
      expect(chosen).toEqual([{ mode: 'client', server: origin, keep_copy: true, profile: slug }]);
      await answer(page, 'Open it');
      await expect(page.locator(PROFILE_BRAND)).toHaveText('Probe reading');
      await expect(page.locator(SETUP)).toHaveCount(0);
    });
  });
});
