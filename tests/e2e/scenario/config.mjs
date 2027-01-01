// The Playwright config of a scenario (tests/e2e/scenario.sh plays its
// steps, a spec at a time): its pages in one browser on its own network,
// one after another.
import { defineConfig } from '@playwright/test';

// Each step's results are its own: a run clears its folder first.
const step = process.env.E2E_STEP;

/** The config of the scenario whose results are in `results`, its browser
 *  started with `args`. */
export const scenarioConfig = ({ results, args = [], use = {} }) => defineConfig({
  testDir: '.',
  outputDir: `${results}/${step}/output`,
  retries: 0,
  forbidOnly: true,
  workers: 1,
  reportSlowTests: null,
  timeout: 300_000,
  expect: { timeout: 20_000 },
  reporter: [['list'], ['html', { outputFolder: `${results}/${step}/report`, open: 'never' }]],
  use: {
    viewport: { width: 1280, height: 800 },
    actionTimeout: 15_000,
    navigationTimeout: 30_000,
    trace: 'retain-on-failure',
    launchOptions: { args },
    ...use,
  },
});
