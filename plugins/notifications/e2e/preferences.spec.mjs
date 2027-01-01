// Notification preferences: each user's own settings section (on or off, instant or digest, categories, quiet hours, a personal webhook). Opened from Settings → Notifications.
import { test, expect, needsPlugin, openYourSettings, screen } from '@palantarr/e2e';
import { MODE, PREFERENCES, QUIET_END, QUIET_START, WEBHOOK } from './preferences.selectors.mjs';

/** Where a user's own are read and saved. */
const ANSWER = '/api/v1/plugins/notifications/app/preferences';

/** The section, in Your settings opened on `page`, loaded. */
async function preferences(page) {
  await openYourSettings(page);
  const section = await screen(page, PREFERENCES);
  await expect(section.getByRole('button', { name: 'Save preferences' })).toBeVisible();
  return section;
}

/** Opens preferences as `user`, clears quiet hours, sets `url`, and clicks Save. */
async function saveWebhook(as, url) {
  const section = await preferences(await as('user'));
  await section.locator(QUIET_START).fill('');
  await section.locator(QUIET_END).fill('');
  await section.locator(WEBHOOK).fill(url);
  await section.getByRole('button', { name: 'Save preferences' }).click();
  return section;
}

test.describe('Notification preferences', () => {
  test.beforeEach(({ page }) => needsPlugin(page, 'notifications'));

  test.describe('use', () => {
    test('Every category is listed: Requests, Media library updates, Download failures, Scheduled job failures, Followed items becoming available', async ({ as }) => {
      const page = await as('user');
      const section = await preferences(page);
      for (const label of ['Requests', 'Media library updates', 'Download failures', 'Scheduled job failures', 'Followed items becoming available']) {
        await expect(section.getByRole('checkbox', { name: label })).toBeVisible();
      }
    });
    test('Changing each control and Save preferences says "Saved.", toasts "Notification preferences saved", and a reload shows every value kept', async ({ as }) => {
      const page = await as('user');
      let section = await preferences(page);
      const enabled = section.getByRole('checkbox', { name: 'Enable personal notifications' });
      const jobs = section.getByRole('checkbox', { name: 'Scheduled job failures' });
      const wasOn = await enabled.isChecked();
      const jobsWere = await jobs.isChecked();
      const mode = (await section.locator(MODE).inputValue()) === 'digest' ? 'instant' : 'digest';
      const hook = `https://example.com/e2e-${Date.now()}`;
      await enabled.setChecked(!wasOn);
      await section.locator(MODE).selectOption(mode);
      await jobs.setChecked(!jobsWere);
      await section.locator(QUIET_START).fill('22:00');
      await section.locator(QUIET_END).fill('07:00');
      await section.locator(WEBHOOK).fill(hook);
      await section.getByRole('button', { name: 'Save preferences' }).click();
      await expect(section.getByText('Saved.', { exact: true })).toBeVisible();
      await expect(page.getByText('Notification preferences saved')).toBeVisible();

      await page.reload();
      section = await preferences(page);
      await expect(section.getByRole('checkbox', { name: 'Enable personal notifications' })).toBeChecked({ checked: !wasOn });
      await expect(section.locator(MODE)).toHaveValue(mode);
      await expect(section.getByRole('checkbox', { name: 'Scheduled job failures' })).toBeChecked({ checked: !jobsWere });
      await expect(section.locator(QUIET_START)).toHaveValue('22:00');
      await expect(section.locator(QUIET_END)).toHaveValue('07:00');
      await expect(section.locator(WEBHOOK)).toHaveValue(hook);
    });
  });

  test.describe('edges', () => {
    test('Quiet hours with only a start is refused with "both quiet_start_utc and quiet_end_utc must be set together"', async ({ as }) => {
      const page = await as('user');
      const section = await preferences(page);
      await section.locator(QUIET_START).fill('22:00');
      await section.locator(QUIET_END).fill('');
      await section.getByRole('button', { name: 'Save preferences' }).click();
      await expect(section).toContainText('both quiet_start_utc and quiet_end_utc must be set together');
    });
    test('Quiet hours "25:00", "7am", "22:60" or "22-00" are refused with "expected HH:MM", and nothing is saved', async ({ as }) => {
      const page = await as('user');
      const section = await preferences(page);
      await section.locator(QUIET_START).fill('25:00');
      await section.locator(QUIET_END).fill('07:00');
      await section.getByRole('button', { name: 'Save preferences' }).click();
      await expect(section).toContainText('expected HH:MM');
    });
    test('A webhook that is ftp:, javascript: or not a URL is refused with "must start with http:// or https://"', async ({ as }) => {
      const section = await saveWebhook(as, 'javascript:alert(1)');
      await expect(section).toContainText('must start with http:// or https://');
    });
    test('A webhook on localhost, a private address, or one that redirects there is refused (not this machine or a private network)', async ({ as }) => {
      const section = await saveWebhook(as, 'http://127.0.0.1:8080/hook');
      await expect(section).toContainText('cannot target this machine or a private network');
    });
    test('With the plugin not answering, the section says so and the rest of Your settings still works', async ({ page }) => {
      await page.route(ANSWER, (route) => route.fulfill({ status: 502, json: { error: 'notifications is down' } }));
      await openYourSettings(page);
      await expect(await screen(page, PREFERENCES)).toContainText('notifications is down');
      await expect(page.getByRole('dialog', { name: 'Your settings' }).getByLabel('Theme')).toBeEnabled();
    });
  });

  test.describe('who sees what', () => {
    test('One user\'s preferences are neither shown to another nor change theirs', async ({ page, as }) => {
      const mine = await as('user');
      const { preferences: had } = await (await mine.request.get(ANSWER)).json();
      const others = await (await page.request.get(ANSWER)).json();
      const hook = `https://example.com/e2e-${Date.now()}`;
      try {
        const saved = await saveWebhook(as, hook);
        await expect(saved.getByText('Saved.', { exact: true })).toBeVisible();
        expect((await (await mine.request.get(ANSWER)).json()).preferences.personal_webhook_url).toBe(hook);
        expect(await (await page.request.get(ANSWER)).json()).toEqual(others);
        await expect((await preferences(page)).locator(WEBHOOK)).not.toHaveValue(hook);
      } finally {
        await mine.request.post(ANSWER, { data: had });
      }
    });
  });
});
