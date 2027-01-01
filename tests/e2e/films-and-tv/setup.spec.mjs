// From nothing, as a person would: a new stack, its plugins approved and
// set in their pages, beside a media server set up by itself.
import { existsSync } from 'node:fs';

import { digestOf } from '../scenario/files.mjs';
import { JELLYFIN, ready, setUp } from '../scenario/jellyfin.mjs';
import { LIBRARIES, LIBRARY, OFFERED } from './places.mjs';
import { addEntries, answer, approveAll, configure, expect, expected, inUse, nowExpected, test } from './steps.mjs';
import { FILMS, SERIES } from './titles.mjs';

test.describe.configure({ mode: 'serial' });

test('a new stack has no films or series, and no one but its admins runs it', async ({ admin, viewer }) => {
  const { rows } = await answer(admin, 'library/page?media_types=movie,series');
  expect(rows).toEqual([]);
  expect((await answer(viewer, 'me')).permissions).not.toContain('manage_plugins');
  const digests = {};
  for (const [dir, titles] of [['films', FILMS], ['series', SERIES]]) {
    for (const { file } of Object.values(titles).flatMap((t) => t.offered)) digests[file] = await digestOf(`${OFFERED}/${dir}/${file}`);
  }
  await nowExpected({ titles: [], digests });
});

test('the admin approves what each plugin asks for', async ({ admin }) => {
  for (const name of ['Palantarr Movies', 'Palantarr TV', 'Palantarr Requests', 'Palantarr HTTP directory', 'Palantarr NFO', 'Jellyfin', 'Activity & Discovery']) {
    await approveAll(admin, name);
  }
});

test('the admin sets the catalogue, the source, a profile and the media server', async ({ admin }) => {
  await configure(admin, 'TMDB', { 'TMDB API Token / Key': 'made-up', 'TMDB API URL': 'http://catalogue' });
  await addEntries(admin, 'Palantarr HTTP directory', 'Directory sources', [
    { Name: 'Open films', 'Directory URL': 'http://source/films/', 'Media type': 'movie', 'In the library': 'No' },
    { Name: 'Open series', 'Directory URL': 'http://source/series/', 'Media type': 'series', 'In the library': 'No' },
  ]);
  await addEntries(admin, 'Palantarr Quality', 'Quality profiles', [
    { 'Profile ID': 'home', Name: 'Home', 'Default for': 'movie, series', Cutoff: '1080p' },
  ]);
  await expect.poll(ready, { message: 'the media server', timeout: 90_000 }).toBe(true);
  // It takes no folder that isn't there: a manager makes its library's
  // when it's first checked.
  await expect.poll(() => LIBRARIES.every((l) => existsSync(l.dir)), { message: "the managers' folders", timeout: 90_000 }).toBe(true);
  const key = await setUp(LIBRARIES);
  await configure(admin, 'Jellyfin', { 'Jellyfin URL': JELLYFIN, 'API key': key, 'Media root': LIBRARY });
  await inUse(admin, 'Jellyfin', 'Media root');
  await inUse(admin, 'Palantarr Quality', 'Quality profiles');
  await nowExpected({ ...await expected(), key });
});
