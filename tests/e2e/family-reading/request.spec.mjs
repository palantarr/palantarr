// A comic not held: asked for on the phone, approved, fetched, filed,
// listed, and read there.
import { askedFor, expect, nowAt, nowComing, read, settled, SETTLES, statusShown, test } from './steps.mjs';
import { COMICS } from './titles.mjs';

test.describe.configure({ mode: 'serial', timeout: SETTLES });

test('a comic asked for on the phone is fetched, filed and listed', async ({ admin, phone }) => {
  await askedFor(phone, admin, 'Comics', COMICS.exciting);
  await nowComing('exciting');
  await settled(admin, phone);
  expect(await statusShown(phone, COMICS.exciting)).toBe('Available');
});

test('and read there', async ({ phone }) => {
  const { from, to } = await read(phone, COMICS.exciting, 3);
  expect([from, to]).toEqual([`Page 1 / ${COMICS.exciting.pages}`, `Page 4 / ${COMICS.exciting.pages}`]);
  await nowAt('user', COMICS.exciting, to);
});
