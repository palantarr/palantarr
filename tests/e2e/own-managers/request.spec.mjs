// Someone who isn't an admin asks for a film and a series; an admin
// approves; the managers fetch and file each themselves, and they watch it.
import { askedFor, expect, nowExpecting, settled, SETTLES, statusShown, test, titleOf, watch } from './steps.mjs';

test.describe.configure({ mode: 'serial' });
test.setTimeout(SETTLES + 120_000);

const [film, series] = [titleOf('bunny'), titleOf('pioneer')];

test('a film asked for and approved is fetched and filed by its manager', async ({ admin, viewer }) => {
  await askedFor(viewer, admin, film.type, film);
  await nowExpecting('bunny');
  await settled(admin, viewer);
});

test('a series asked for and approved has its episodes, the same', async ({ admin, viewer }) => {
  await askedFor(viewer, admin, series.type, series);
  await nowExpecting('pioneer');
  await settled(admin, viewer);
});

test('whoever asked is told both are available, and plays them', async ({ viewer }) => {
  for (const title of [film, series]) expect(await statusShown(viewer, title)).toBe('Available');
  await watch(viewer, 'movie', film, { from: 0, to: 20 });
  await watch(viewer, 'series', series, { from: 0, to: 300 });
});
