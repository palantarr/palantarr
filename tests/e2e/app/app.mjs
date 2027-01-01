// The installed app, for the journeys and the guides' pictures: Playwright's
// `test` with `app` (its window's page, on a device not set up) and `server`
// (the way to it), on the device E2E_DEVICE names (android, windows).
import { test as base, expect } from '@playwright/test';

import { installed } from './installed.mjs';
import { ORIGIN, Way } from './way.mjs';

export { expect };
export { ORIGIN, SERVER } from './way.mjs';

const { App, device: open } = await import(`./${process.env.E2E_DEVICE || 'android'}.mjs`);

export const test = base.extend({
  device: [async ({}, use) => open(use), { scope: 'worker' }],
  way: [async ({}, use) => {
    const way = new Way(process.env.E2E_UPSTREAM, process.env.E2E_LISTEN || '127.0.0.1');
    await way.open();
    await use(way);
    await way.close();
  }, { scope: 'worker' }],
  /** The server: `stop()` and `start()`, on again after the test; and
   *  `hold(text)`, the answer to what has `text` in it, until `release()`. */
  server: async ({ way }, use) => {
    await use({
      stop: () => way.close(), start: () => way.open(),
      hold: (text) => way.hold(text), held: () => way.held.length, release: () => way.release(),
    });
    way.release();
    await way.open();
  },
  baseURL: ORIGIN,
  // `server` first: the way there is open before the app starts.
  app: async ({ device, server }, use, testInfo) => installed(new App(device, testInfo), use, testInfo),
});
