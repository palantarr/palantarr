// Every container made again, the login's too: it keeps who's signed in in
// memory, so the device is signed out. It says so, and what's kept on it is
// read on; where that got to waits to go.
import { answer, expect, expected, nowAt, read, test } from './steps.mjs';
import { BOOKS } from './titles.mjs';

test('the device says to sign in again, and is read on', async ({ device }) => {
  await expect.poll(async () => (await answer(device, 'sync/status')).sign_in, { message: 'signed out', timeout: 60_000 }).toBe(true);
  await device.goto('/app.html#home');
  await device.getByRole('button', { name: 'Navigation' }).tap();
  const says = device.locator('#mode-badge');
  await expect(says).toBeInViewport();
  await expect(says).toContainText('A copy, signed out');
  await expect(says).toHaveAttribute('title', /Sign in to .+ again\..+what's kept here stays/);

  const { places } = await expected();
  const { from, to } = await read(device, BOOKS.screw, 2);
  expect(from, 'its place, kept on the device').toBe(places.user[BOOKS.screw.title]);
  expect((await answer(device, 'sync/status')).pending, 'changes waiting to go').toBeGreaterThan(0);
  await nowAt('user', BOOKS.screw, to);
});
