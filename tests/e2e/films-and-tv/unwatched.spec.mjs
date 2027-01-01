// The media server gone: a film asked for meanwhile is fetched and filed
// all the same, and the library says who didn't answer.
import { LIBRARY } from './places.mjs';
import { names } from '../scenario/files.mjs';
import { askedFor, expect, listedWithout, nowExpecting, statusShown, test, titleOf } from './steps.mjs';

const film = titleOf('zvezda');

test('a film asked for with the media server gone is fetched, and whoever asked is told', async ({ admin, viewer }) => {
  await askedFor(viewer, admin, 'Movies', film);
  await expect.poll(() => names(LIBRARY), { message: 'filed', timeout: 60_000 }).toContain(film.filed[0][1]);
  await expect.poll(() => statusShown(viewer, film), { timeout: 60_000 }).toBe('Available');
  await nowExpecting('zvezda');
});

test("the library names the media server as not answering, and lists the rest", async ({ viewer }) => {
  const rows = await listedWithout(viewer, 'jellyfin-integration');
  expect(rows.map((r) => r.title)).toContain(film.title);
});
