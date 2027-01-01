// A comic asked for, its download caught under way: the server goes next.
import { askedFor, caughtUnderWay, expect, statusShown, test } from './steps.mjs';
import { COMICS } from './titles.mjs';

test('a comic is being fetched, and whoever asked sees how far it is', async ({ admin, phone }) => {
  await askedFor(phone, admin, 'Comics', COMICS.kites);
  await caughtUnderWay('kites');
  await expect.poll(() => statusShown(phone, COMICS.kites)).toMatch(/^Downloading/);
});
