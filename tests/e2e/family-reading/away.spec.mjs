// The server out of the device's reach, and the same two titles read on
// both sides: the comic last on the device, the book last on the server.
import { answer, expect, expected, nowAt, read, test } from './steps.mjs';
import { BOOKS, COMICS } from './titles.mjs';

test('with the server away, both are read on, there and here', async ({ phone, device }) => {
  await expect.poll(async () => (await answer(device, 'sync/status')).error, { message: "the device's last pass", timeout: 60_000 }).toBeTruthy();
  const { places } = await expected();

  const comicThere = await read(phone, COMICS.lantern, 1);
  const comicHere = await read(device, COMICS.lantern, 3);
  expect(comicHere.from, 'its place, kept on the device').toBe(places.user[COMICS.lantern.title]);
  expect(comicHere.to).not.toBe(comicThere.to);

  const bookHere = await read(device, BOOKS.screw, 1);
  expect(bookHere.from, 'its place, kept on the device').toBe(places.user[BOOKS.screw.title]);
  const bookThere = await read(phone, BOOKS.screw, 4);
  expect(bookThere.to).not.toBe(bookHere.to);

  // The device has its own until then.
  expect((await read(device, BOOKS.screw, 0)).from).toBe(bookHere.to);
  expect((await answer(device, 'sync/status')).pending, 'changes waiting to go').toBeGreaterThan(0);
  await nowAt('user', COMICS.lantern, comicHere.to);
  await nowAt('user', BOOKS.screw, bookThere.to);
});
