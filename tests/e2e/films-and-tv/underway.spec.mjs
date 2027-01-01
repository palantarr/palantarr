// A film asked for, its download caught under way: the server goes next.
import { askedFor, caughtUnderWay, expect, statusShown, test, titleOf } from './steps.mjs';

test('a film is being fetched, and whoever asked sees how far it is', async ({ admin, viewer }) => {
  await askedFor(viewer, admin, 'Movies', titleOf('bunny'));
  await caughtUnderWay('bunny');
  await expect.poll(() => statusShown(viewer, titleOf('bunny'))).toMatch(/^Downloading/);
});
