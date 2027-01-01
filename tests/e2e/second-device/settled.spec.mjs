// What came before changed nothing on either side, and stops nothing after.
import { goesBothWays, settled, test } from './steps.mjs';

const after = process.env.E2E_AFTER;

test(`after ${after}, both sides have what they had, once`, async ({ server, device }) => {
  await settled(server, device);
});

test(`after ${after}, a save goes both ways`, async ({ server, device }) => {
  await goesBothWays(server, device, { inBrowser: 'shocklobster', byProgram: 'ucity' });
});
