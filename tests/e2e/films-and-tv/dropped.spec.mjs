// A season asked for, its downloads caught under way: the source goes next.
import { askedFor, caughtUnderWay, test, titleOf } from './steps.mjs';

test('a season is being fetched', async ({ admin, viewer }) => {
  await askedFor(viewer, admin, 'Series', titleOf('pioneer'));
  await caughtUnderWay('pioneer');
});
