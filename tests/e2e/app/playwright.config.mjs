// The journeys of the installed app on a device (run.sh runs them, a
// project for each kind of server): one device, so one at a time.
import { defineConfig } from '@playwright/test';

// Each server's results of its own: a run clears its folder first.
const device = process.env.E2E_DEVICE || 'android';
const results = `../results/${device}/${process.env.E2E_REPORT || 'all'}`;

export default defineConfig({
  testDir: 'journeys',
  outputDir: `${results}/output`,
  retries: 0,
  forbidOnly: true,
  workers: 1,
  timeout: 120_000,
  expect: { timeout: 20_000 },
  // The other browser's: with none, a hang there is the test's whole time.
  use: { actionTimeout: 15_000, navigationTimeout: 30_000 },
  reporter: [['list'], ['html', { outputFolder: `${results}/report`, open: 'never' }]],
  projects: [
    { name: 'open', testMatch: ['open.spec.mjs', { android: 'phone.spec.mjs', windows: 'window.spec.mjs' }[device]] },
    { name: 'login', testMatch: 'login.spec.mjs' },
  ],
});
