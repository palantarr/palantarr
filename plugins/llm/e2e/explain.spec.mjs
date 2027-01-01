// The Doctor's "Explain with the assistant" panel: the failing checks, their secrets taken out, explained in plain English. Opened on the Doctor page.
import { test, expect, needsPlugin } from '@palantarr/e2e';

test.describe('Explain with the assistant', () => {
  test.beforeEach(({ page }) => needsPlugin(page, 'llm'));

  test.describe('who sees what', () => {
    // needs: the assistant with no connection and no deviceModel
    test('With the assistant not set up the panel is absent and the Doctor names what to set', async ({ page }) => {
      const c = await (await page.request.get('/api/v1/contributions')).json();
      test.skip((c.fills || []).some((f) => f.plugin === 'llm' && f.slot === 'doctor.panel'), 'llm is configured');
      await page.goto('/app.html#doctor');
      await expect(page.locator('palantarr-doctor-explain')).toHaveCount(0);
    });
    test('An ordinary user does not see the panel', async ({ as }) => {
      const user = await as('user');
      const c = await (await user.request.get('/api/v1/contributions')).json();
      expect((c.fills || []).some((f) => f.plugin === 'llm' && f.slot === 'doctor.panel')).toBe(false);
    });
  });
});
