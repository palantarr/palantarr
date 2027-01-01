// A book and a comic read some pages in on a phone, closed, and come back
// to; and the admin's own place in the same ones.
import { closeReader } from '../android/steps.mjs';
import { expect, firstWords, nowAt, open, place, read, rotate, test, turn, wordsShown } from './steps.mjs';
import { BOOKS, COMICS } from './titles.mjs';

test.describe.configure({ mode: 'serial' });

for (const title of [COMICS.lantern, BOOKS.screw]) {
  test(`${title.title}: come back to on the phone where it was left`, async ({ phone }) => {
    const { to } = await read(phone, title, 5);
    expect((await read(phone, title, 0)).from).toBe(to);
    await nowAt('user', title, to);
  });
}

test("the admin's place in each is their own", async ({ admin, phone }) => {
  for (const title of [COMICS.lantern, BOOKS.screw]) {
    const reader = await open(admin, title);
    expect(await place(reader), 'from the start').toMatch(/^(Ch 1\/|Page 1(–2)? )/);
    await reader.getByRole('button', { name: 'Next →' }).click();
    await expect.poll(() => place(reader)).not.toMatch(/^(Ch 1\/|Page 1(–2)? )/);
    const at = await place(reader);
    await closeReader(admin);
    await nowAt('admin', title, at);
    const again = await open(admin, title);
    expect(await place(again), 'where the admin left it').toBe(at);
    await closeReader(admin);
  }
  const { from } = await read(phone, COMICS.lantern, 0);
  expect(from).toBe('Page 6 / 12');
});

test('the phone turned on its side shows the words it did, and so does opening it so', async ({ phone }) => {
  const reader = await open(phone, BOOKS.screw);
  const at = await place(reader);
  await turn(phone, reader);
  const words = await firstWords(reader);
  await rotate(phone);
  await expect.poll(() => wordsShown(reader), { message: 'on its side' }).toContain(words);
  await closeReader(phone);
  const again = await open(phone, BOOKS.screw);
  expect(await wordsShown(again), 'opened on its side').toContain(words);
  await closeReader(phone);
  await rotate(phone);
  const upright = await open(phone, BOOKS.screw);
  expect(await wordsShown(upright), 'opened upright again').toContain(words);
  await upright.getByRole('button', { name: '← Prev' }).tap();
  await expect.poll(() => place(upright)).toBe(at);
  await closeReader(phone);
});

test('the comic on its side, two pages at once or one, stays at its page', async ({ phone }) => {
  await rotate(phone);
  const reader = await open(phone, COMICS.lantern);
  await expect.poll(() => place(reader)).toMatch(/^Page 6(–7)? /);
  await closeReader(phone);
  await rotate(phone);
  expect((await read(phone, COMICS.lantern, 0)).from).toBe('Page 6 / 12');
});
