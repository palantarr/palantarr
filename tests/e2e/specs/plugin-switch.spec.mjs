// A plugin that's off: the Plugins page and its details say so and why, and an admin turns it on there.
// Opened by Plugins in the sidebar (#plugins); a plugin's details open in the inspector.
import { test, expect } from '@palantarr/e2e';
import { INSPECTOR, TOAST, rewrite } from './shell.selectors.mjs';

/** The Plugins page's own table (the store left out), its first plugin
 *  `Probe`, off until it's turned on, with a switch of its own or (`own`
 *  false) its services'. What's sent to switch it. */
async function openOff(page, own = true) {
  const sent = [];
  let on = false;
  await rewrite(page, /\/api\/v1\/contributions$/, (c) => ({ ...c, views: (c.views || []).filter((v) => !v.plugins_page) }));
  await rewrite(page, /\/api\/v1\/plugins$/, ([first, ...rest]) => [{
    ...first, name: 'Probe', off: on ? undefined : 'Off until an admin turns it on.', switch: own ? on : undefined,
  }, ...rest]);
  await page.route(/\/api\/v1\/plugins\/[^/]+\/switch$/, (route) => {
    sent.push(route.request().postDataJSON());
    on = sent.at(-1).enabled;
    return route.fulfill({ json: { enabled: on } });
  });
  await page.goto('/app.html#plugins');
  const row = page.locator('main table tbody tr', { hasText: 'Probe' });
  await row.locator('a.link').click();
  return { row, sent, panel: page.locator(INSPECTOR) };
}

test.describe('A plugin that is off', () => {
  test('reads Off on the Plugins page, says why in its details, and is turned on and off there', async ({ page }) => {
    const { row, sent, panel } = await openOff(page);
    await expect(row).toContainText('Off');
    await expect(panel).toContainText('Off until an admin turns it on.');
    await panel.getByRole('button', { name: 'Turn on' }).click();
    await expect(page.locator(TOAST)).toHaveText('Probe: on');
    await expect(panel.getByRole('button', { name: 'Turn off' })).toBeFocused();
    await expect(row).toContainText('Running');
    await panel.getByRole('button', { name: 'Turn off' }).click();
    await expect(panel).toContainText('Off until an admin turns it on.');
    expect(sent).toEqual([{ enabled: true }, { enabled: false }]);
  });

  test('offering a service, leads to Settings, where its services are switched', async ({ page }) => {
    const { panel } = await openOff(page, false);
    await expect(panel.getByRole('button', { name: 'Turn on' })).toHaveCount(0);
    await panel.getByRole('button', { name: 'Open Settings' }).click();
    await expect(page.getByRole('dialog')).toContainText('Providers');
  });
});
