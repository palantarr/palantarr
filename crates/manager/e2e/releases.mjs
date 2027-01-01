// The Releases action every manager's inspector shares (crates/manager/ui),
// on a backend stood in for: nothing is searched for, grabbed or blocked.
// `manager` is `{ plugin, kind, element }`: its id, its media type and its
// action's element.
import { test, expect, fakeApp, openItem, refused, screen } from '@palantarr/e2e';

const TAKEN = { candidate: { title: 'Lantern.Hours.1080p', size_bytes: 2147483648 }, quality: '1080p', score: 40 };
const REJECTED = { candidate: { title: 'Lantern.Hours.CAM', size_bytes: 1024 }, quality: 'cam', rejected: 'below the profile' };

/** Its Releases action on a title of `manager`'s, its backend answering
 *  `answers`: the action, and what was written. */
export async function releasesOn(page, { plugin, kind, element }, answers = {}) {
  const written = await fakeApp(page, plugin, { monitor: { kept: false }, releases: { releases: [TAKEN, REJECTED], failures: [] }, ...answers });
  await openItem(page, { plugin, media_type: kind, id: 'e2e-1', title: 'Lantern Hours', in_library: true, fields: {} });
  const action = await screen(page, element);
  await expect(action.getByRole('button', { name: 'Releases', exact: true })).toBeVisible();
  return { action, written };
}

/** What each manager's own Releases is held to. */
export function releasesListed(manager) {
  test('Releases lists what the indexers have as the profile judges it, and Grab hands over the one picked, once', async ({ page }) => {
    const { action, written } = await releasesOn(page, manager, { grab: { grabbed: true } });
    await action.getByRole('button', { name: 'Releases', exact: true }).click();
    const row = (title) => action.getByRole('row').filter({ hasText: title });
    await expect(row('Lantern.Hours.CAM')).toContainText('below the profile');
    await row('Lantern.Hours.1080p').getByRole('button', { name: 'Grab' }).evaluate((b) => { b.click(); b.click(); });
    await expect(page.locator('#toast')).toContainText('Grabbed Lantern.Hours.1080p');
    expect(written).toEqual([['grab', { id: 'e2e-1', release: TAKEN.candidate }]]);
  });
}

/** What the shared screen does besides, which one manager's run holds. */
export function releasesShared(manager) {
  test('Blocklist blocks the release for its title; one that fails says why and can be pressed again', async ({ page }) => {
    let failing = true;
    const { action, written } = await releasesOn(page, manager, { blocklist: () => (failing ? refused('the store is down', 500) : {}) });
    await action.getByRole('button', { name: 'Releases', exact: true }).click();
    const block = action.getByRole('row').filter({ hasText: '1080p' }).getByRole('button', { name: 'Blocklist' });
    await block.click();
    await expect(page.locator('#toast')).toContainText('the store is down');
    failing = false;
    await block.click();
    await expect(page.locator('#toast')).toContainText('Blocklisted Lantern.Hours.1080p');
    expect(written.at(-1)).toEqual(['blocklist', { id: 'e2e-1', release: 'Lantern.Hours.1080p' }]);
  });
  test('A title kept says whether it is searched for, and is taken off and put back', async ({ page }) => {
    const { action } = await releasesOn(page, manager, {
      monitor: (body) => (body ? { monitored: body.monitored, message: `monitored: ${body.monitored}` } : { kept: true, monitored: true }),
    });
    await action.getByRole('button', { name: 'Unmonitor', exact: true }).click();
    await expect(page.locator('#toast')).toContainText('monitored: false');
    await action.getByRole('button', { name: 'Monitor', exact: true }).click();
    await expect(action.getByRole('button', { name: 'Unmonitor', exact: true })).toBeVisible();
  });
  test('An ordinary user has no Releases, and a grab, blocklist or monitor of theirs is refused', async ({ as }) => {
    const page = await as('user');
    const { plugin, kind } = manager;
    const { fills } = await (await page.request.get('/api/v1/contributions')).json();
    expect(fills.filter((f) => f.plugin === plugin && f.slot === 'item.action')).toEqual([]);
    for (const path of ['grab', 'blocklist', 'monitor']) {
      const answer = await page.request.post(`/api/v1/plugins/${plugin}/app/${path}`, { data: { id: `no-such-${kind}`, release: 'none', monitored: false } });
      expect(answer.status(), path).toBe(403);
    }
  });
}
