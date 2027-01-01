// At the end, the device signed in again: it's in step, and each title is
// where it was left, there and on the server.
import { inStep, inTheirPlaces, test } from './steps.mjs';

test('the device is in step, and each title opens where it was left', async ({ phone, device }) => {
  await inStep(device);
  await inTheirPlaces({ user: device });
  await inTheirPlaces({ user: phone });
});
