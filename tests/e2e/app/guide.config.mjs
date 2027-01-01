// The guides' phone pictures (`./palantarr.sh android-e2e --guide`), on the
// journeys' steps: never part of a test run.
import { defineConfig } from '@playwright/test';

import journeys from './playwright.config.mjs';

export default defineConfig({ ...journeys, testDir: 'guide', projects: [{ name: 'open', testMatch: '*.capture.mjs' }] });
