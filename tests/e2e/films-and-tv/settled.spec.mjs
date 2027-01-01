// After each thing that happens to the stack: everything asked for is here,
// once, byte for byte, and nothing was fetched twice.
import { endedSince, SETTLES, settled, test } from './steps.mjs';

test.setTimeout(SETTLES + 120_000);

test(`everything settles, after ${process.env.E2E_AFTER}`, async ({ admin, viewer }) => {
  await settled(admin, viewer);
  await endedSince(process.env.E2E_SINCE);
});
