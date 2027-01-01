// Signs each of the stack's users in once, through its real login, and keeps
// their browser state for the specs.
import { test as setup } from '@playwright/test';

import { USERS, signIn, signedIn } from './palantarr.mjs';

for (const who of Object.keys(USERS)) {
  setup(`${who} signs in`, async ({ page }) => {
    await signIn(page, who);
    await page.context().storageState({ path: signedIn(who) });
  });
}
