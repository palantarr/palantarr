// A title opened by a viewer that can't yet: an admin is asked, there and
// then, for what its plugin waits to have approved; and what couldn't be
// done is said until it's closed.
import { test, expect, openItem } from '@palantarr/e2e';
import { TOAST, probeItem, rewrite } from './shell.selectors.mjs';

const GRANTS = '**/api/v1/broker/grants';
const WHY = "The projector didn't start: no lamp";

/** Item `probe-1` in its panel, its one viewer a stand-in's whose check
 *  answers `check()`, waiting for `files` where it has any. */
async function withViewer(page, check, files) {
  const viewer = { plugin: 'lantern', id: 'show', label: 'Lantern', verb: 'play', accepts: ['probe/reel'], check: 'lamp', open: { kind: 'link' } };
  await rewrite(page, '**/api/v1/contributions', (c) => ({ ...c, viewers: [viewer] }));
  const grant = { consumer: 'lantern', consumer_name: 'Lantern', capability: 'fetches.lamp', reason: 'Lights the reel', effective_allowed: false, files };
  await page.route(GRANTS, (route) => route.fulfill({ json: { grants: files ? [grant] : [] } }));
  await page.route('**/api/v1/viewers/lantern/show/available**', (route) => route.fulfill({ json: check() }));
  return openItem(page, probeItem({ plugin: 'lantern', in_library: true, available: true, asset_types: ['probe/reel'] }));
}

test.describe('Opening a title', () => {
  test("Why nothing could open it is said until it's closed", async ({ page }) => {
    const panel = await withViewer(page, () => ({ available: false, missing: WHY }));
    await panel.getByRole('button', { name: 'Play', exact: true }).click();
    const said = page.locator(TOAST);
    await expect(said).toContainText(WHY);
    await expect(page.getByRole('alert').filter({ hasText: WHY })).toBeVisible();
    await page.waitForTimeout(4_000);
    await expect(said).toBeVisible();
    await said.getByRole('button', { name: 'Close' }).click();
    await expect(said).toBeHidden();
    await expect(panel).toBeVisible();
  });

  for (const [answer, button] of [['yes', 'Approve'], ['no', 'Cancel']]) {
    test(`An admin is asked for what its plugin has to download: ${answer}`, async ({ page }) => {
      let approved = false;
      await page.route(`${GRANTS}/lantern/fetches.lamp`, (route) => {
        approved = route.request().postDataJSON().approved;
        return route.fulfill({ json: {} });
      });
      const files = { count: 2, size: 3 << 20, from: ['lamps.example'] };
      const panel = await withViewer(page, () => ({ available: false, missing: approved ? WHY : 'asked before it was approved' }), files);
      await panel.getByRole('button', { name: 'Play', exact: true }).click();
      const dialog = page.getByRole('dialog').filter({ hasText: 'Lantern needs to download something first' });
      await expect(dialog).toContainText('Lights the reel');
      await expect(dialog).toContainText('3.0 MiB in all, from lamps.example');
      await dialog.getByRole('button', { name: button, exact: true }).click();
      await expect(page.locator(TOAST)).toContainText(answer === 'yes' ? WHY : "its download (lamp) isn't approved");
      expect(approved).toBe(answer === 'yes');
    });
  }
});
