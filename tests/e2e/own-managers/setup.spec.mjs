// A new stack beside the programs there already, set up as a person would:
// where each is and its key, in its plugin's settings, and what each plugin
// asks for approved. What there was is there, once, for everyone to watch.
import { JELLYFIN } from '../scenario/jellyfin.mjs';
import { KEY, QBITTORRENT, RADARR, SONARR } from './managers.mjs';
import { answer, approveAll, configure, expect, expected, inUse, settled, test, titleOf, watch } from './steps.mjs';

test.describe.configure({ mode: 'serial' });

test('a new stack has no films or series', async ({ admin, viewer }) => {
  expect((await answer(admin, 'library/page?media_types=movie,series')).rows).toEqual([]);
  expect((await answer(viewer, 'me')).permissions).not.toContain('manage_plugins');
});

test('the admin approves what each plugin asks for, and says where each program is', async ({ admin }) => {
  for (const name of ['Radarr', 'Sonarr', 'qBittorrent', 'Jellyfin', 'Palantarr Requests', 'Activity & Discovery']) await approveAll(admin, name);
  const { key } = await expected();
  await configure(admin, 'Radarr', { 'Radarr URL': RADARR.url, 'API key': KEY });
  await configure(admin, 'Sonarr', { 'Sonarr URL': SONARR.url, 'API key': KEY });
  await configure(admin, 'qBittorrent', { 'qBittorrent URL': QBITTORRENT.url, Username: QBITTORRENT.username, Password: QBITTORRENT.password });
  await configure(admin, 'Jellyfin', { 'Jellyfin URL': JELLYFIN, 'API key': key });
  for (const name of ['Radarr', 'Sonarr', 'qBittorrent', 'Jellyfin']) await inUse(admin, name, `${name} URL`);
});

test('each title there was is listed once, available, and no file is touched', async ({ admin, viewer }) => {
  await settled(admin, viewer);
});

test("someone who isn't an admin plays them", async ({ viewer }) => {
  await watch(viewer, 'movie', titleOf('general'), { from: 0, to: 60 });
  await watch(viewer, 'series', titleOf('ranger'), { from: 0, to: 600 });
});
