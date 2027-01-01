// After each thing that happens to the stack: everything there was and was
// asked for is there, once, byte for byte, and no manager was asked twice.
import { settled, SETTLES, test } from './steps.mjs';

test.setTimeout(SETTLES + 120_000);

test(`everything settles, after ${process.env.E2E_AFTER}`, async ({ admin, viewer }) => {
  await settled(admin, viewer);
});
