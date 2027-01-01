// Their own device, keeping a copy of the server: it lists what they may
// read, and keeps a comic and a book to read without it.
import { IN_LIBRARY, keepOffline, openLibrary, openTitle, readyForOffline } from '../android/steps.mjs';
import { expect, inTheirPlaces, test, typeOf } from './steps.mjs';
import { BOOKS, COMICS, FOR_ADULTS } from './titles.mjs';

test.describe.configure({ mode: 'serial' });

test('the device lists what they may read, and nothing else', async ({ device }) => {
  await readyForOffline(device);
  for (const title of FOR_ADULTS) {
    const shown = await openLibrary(device, typeOf(title));
    await expect(shown.locator(IN_LIBRARY, { hasText: title.title })).toHaveCount(0);
  }
});

for (const title of [COMICS.lantern, BOOKS.screw]) {
  test(`${title.title} is kept on it`, async ({ device }) => {
    await keepOffline(await openTitle(device, await openLibrary(device, typeOf(title)), title.title));
  });
}

test('each opens there where it was left on the phone', async ({ device }) => {
  await inTheirPlaces({ user: device });
});
