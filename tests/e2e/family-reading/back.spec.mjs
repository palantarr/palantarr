// The server in reach again: the place reached last in each title is the
// one on both sides, and the device says it's in step.
import { inStep, inTheirPlaces, test } from './steps.mjs';

test('the place reached last is on both', async ({ phone, device }) => {
  await inStep(device);
  await inTheirPlaces({ user: phone });
  await inTheirPlaces({ user: device });
});
