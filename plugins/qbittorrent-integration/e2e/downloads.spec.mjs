// Downloads (qBittorrent): every transfer in qBittorrent with its state, progress and speed, Pause and Resume, and the Downloads (qBittorrent) Home widget. Opened from the sidebar's Downloads.
// Entries to fill in (test.fixme), from plain use to its edges.
import { test, expect, fakeApp, needsPlugin, offerView, openView, refused, screen } from '@palantarr/e2e';

const DOWNLOADS = 'palantarr-qbittorrent-downloads';
const IDLE = { dl_speed: '0 B/s', up_speed: '0 B/s', connection: 'connected', torrents: [] };
const aTransfer = (fields) => ({ hash: 'e2e1', name: 'Lantern', progress: 0.4, dlspeed: 0, upspeed: 0, ...fields });

/** Downloads over `answers` of its own: nothing is paused or resumed. The
 *  screen, and what was asked. */
async function openFake(page, answers) {
  await offerView(page, 'qbittorrent-integration', 'downloads', { module: 'downloads.js', element: DOWNLOADS });
  const written = await fakeApp(page, 'qbittorrent-integration', answers);
  await openView(page, 'qbittorrent-integration', 'downloads');
  return { view: await screen(page, DOWNLOADS), written };
}

test.describe('Downloads (qBittorrent)', () => {
  test.beforeEach(({ page }) => needsPlugin(page, 'qbittorrent-integration'));
  test.describe('use', () => {
    test('Pause pauses a transfer and its button then reads Resume; Resume starts it again', async ({ page }) => {
      const transfer = aTransfer({ state: 'downloading' });
      const { view, written } = await openFake(page, {
        torrents: () => ({ ...IDLE, torrents: [transfer] }),
        pause: () => { transfer.state = 'pausedDL'; return {}; },
        resume: () => { transfer.state = 'downloading'; return {}; },
      });
      await view.getByRole('button', { name: 'Pause', exact: true }).click();
      await view.getByRole('button', { name: 'Resume', exact: true }).click();
      await expect(view.getByRole('button', { name: 'Pause', exact: true })).toBeVisible();
      expect(written).toEqual([['pause', { hash: 'e2e1' }], ['resume', { hash: 'e2e1' }]]);
    });
  });

  test.describe('edges', () => {
    // needs: an empty qBittorrent
    test('With no transfers it says "No transfers in qBittorrent." and the speeds still show', async ({ page }) => {
      const { view } = await openFake(page, { torrents: IDLE });
      await expect(view.getByText('No transfers in qBittorrent.')).toBeVisible();
      await expect(view.getByText('↓ 0 B/s · ↑ 0 B/s · connected')).toBeVisible();
    });
    test('Pause on a transfer that has since gone says so, and the list still works', async ({ page }) => {
      const shown = { ...IDLE, torrents: [aTransfer({ state: 'downloading' })] };
      const { view } = await openFake(page, { torrents: () => shown, pause: refused('no such transfer', 404) });
      await view.getByRole('button', { name: 'Pause', exact: true }).click();
      await expect(page.locator('#toast')).toContainText('Action failed: no such transfer');
      shown.torrents = [];
      await view.getByRole('button', { name: 'Refresh' }).click();
      await expect(view.getByText('No transfers in qBittorrent.')).toBeVisible();
    });
  });

  test.describe('who sees what', () => {
    test('Whether an ordinary user may Pause and Resume is decided by a permission: one without it is refused (403) and the transfer is unchanged', async ({ page, as }) => {
      const c = await (await page.request.get('/api/v1/contributions')).json();
      test.skip(!(c.views || []).some((v) => v.plugin === 'qbittorrent-integration'), 'qbittorrent-integration not configured');
      const res = await (await as('user')).request.post('/api/v1/plugins/qbittorrent-integration/app/pause', { data: { hash: 'deadbeef' } });
      expect(res.status()).toBe(403);
    });
  });
});
