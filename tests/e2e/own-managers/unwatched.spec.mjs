// The media server gone: a film asked for meanwhile is fetched and filed
// all the same, and the library says who didn't answer.
import { names } from '../scenario/files.mjs';
import { LIBRARY } from './places.mjs';
import { askedFor, expect, listedWithout, nowExpecting, statusShown, test, titleOf } from './steps.mjs';

const film = titleOf('cosmos');

test('a film asked for with the media server gone is fetched, and whoever asked is told', async ({ admin, viewer }) => {
  await askedFor(viewer, admin, film.type, film);
  await nowExpecting('cosmos');
  await expect.poll(() => names(LIBRARY), { message: 'filed', timeout: 240_000 }).toContain(film.files[0].at);
  await expect.poll(() => statusShown(viewer, film), { timeout: 60_000 }).toBe('Available');
});

test('the library names the media server as not answering, and lists every title', async ({ viewer }) => {
  const rows = await listedWithout(viewer, 'jellyfin-integration');
  const all = ['general', 'sintel', 'ranger', 'bunny', 'pioneer', 'elephants', 'tears', 'cosmos'];
  expect(rows.map((r) => `${r.title}: ${r.available}`).sort()).toEqual(all.map((n) => `${titleOf(n).title}: true`).sort());
});
