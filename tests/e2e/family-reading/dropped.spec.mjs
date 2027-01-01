// A comic asked for, its download caught under way: the source goes next.
import { askedFor, caughtUnderWay, test } from './steps.mjs';
import { COMICS } from './titles.mjs';

test('a comic is being fetched', async ({ admin, phone }) => {
  await askedFor(phone, admin, 'Comics', COMICS.rockets);
  await caughtUnderWay('rockets');
});
