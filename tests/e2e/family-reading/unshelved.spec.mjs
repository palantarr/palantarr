// The book server gone: the library says who didn't answer and lists the
// rest, a comic asked for meanwhile comes all the same, and a book kept on
// the device is read there.
import { openLibrary } from '../android/steps.mjs';
import { askedFor, expect, expected, library, nowComing, read, statusShown, test } from './steps.mjs';
import { BOOKS, COMICS } from './titles.mjs';

test.describe.configure({ mode: 'serial' });

test('the library names it as not answering, and lists the rest', async ({ phone }) => {
  // Until its last answer is asked for again, there's nothing to say.
  await expect.poll(async () => (await library(phone)).failures, { message: 'who did not answer', timeout: 120_000 })
    .toEqual([expect.stringMatching(/^komga-integration: /)]);
  await phone.goto('/app.html#home');
  await expect(await openLibrary(phone, 'comic')).toContainText('(showing what it last had)');
  const titles = (await library(phone)).rows.map((r) => r.title);
  expect(titles).toEqual(expect.arrayContaining([COMICS.lantern.title, BOOKS.screw.title]));
});

test('a comic asked for meanwhile is fetched, and whoever asked is told', async ({ admin, phone }) => {
  await askedFor(phone, admin, 'Comics', COMICS.wells);
  await expect.poll(() => statusShown(phone, COMICS.wells), { timeout: 90_000 }).toBe('Available');
  await nowComing('wells');
});

test('the book kept on the device is read there', async ({ device }) => {
  const { places } = await expected();
  expect((await read(device, BOOKS.screw, 0)).from).toBe(places.user[BOOKS.screw.title]);
});
