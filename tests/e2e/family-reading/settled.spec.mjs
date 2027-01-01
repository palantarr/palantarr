// After each thing that happens to the stack: every file is here, once, byte
// for byte, each title listed once, and each person where they were.
import { endedSince, SETTLES, settled, test } from './steps.mjs';

test.setTimeout(SETTLES + 120_000);

test(`everything settles, after ${process.env.E2E_AFTER}`, async ({ admin, phone }) => {
  await settled(admin, phone);
  await endedSince(process.env.E2E_SINCE);
});
