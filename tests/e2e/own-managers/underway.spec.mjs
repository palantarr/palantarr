// A film asked for, its download caught under way: the server goes next.
import { askedFor, caughtUnderWay, statusShown, expect, test, titleOf } from './steps.mjs';

test('a film is being fetched, and whoever asked sees it is on its way', async ({ admin, viewer }) => {
  const film = titleOf('elephants');
  await askedFor(viewer, admin, film.type, film);
  await caughtUnderWay('elephants');
  expect(await statusShown(viewer, film)).toMatch(/^(On its way|Downloading)/);
});
