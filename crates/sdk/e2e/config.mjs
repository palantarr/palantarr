// The Playwright config every run of browser specs shares: palantarr's own
// (tests/e2e) and a plugin's in a repository of its own. Each project signs
// in first, through the stack's real login (sign-in.setup.mjs).
//
//   import { stackConfig } from '@palantarr/e2e/config';
//   export default stackConfig({ projects: [{ name: 'shelf', testDir: 'e2e' }] });
import { fileURLToPath } from 'node:url';

import { defineConfig } from '@playwright/test';

/** The config for `projects` (each `{ name, testDir }`), against the stack
 *  at E2E_BASE_URL, its results in `results/`. */
export function stackConfig({ projects }) {
  const base = process.env.E2E_BASE_URL;
  if (!base) throw new Error('E2E_BASE_URL: the stack to test, e.g. http://palantarr.localhost');
  // The stack's host resolves to this machine's loopback; in a container
  // that's the container's, so the browser is pointed at the host instead.
  const resolve = process.env.E2E_RESOLVE;
  return defineConfig({
    testMatch: '**/*.spec.mjs',
    outputDir: 'results/output',
    // A failure is a failure: no retries to hide a flaky one, its trace kept.
    retries: 0,
    forbidOnly: true,
    workers: 4,
    timeout: 30_000,
    expect: { timeout: 10_000 },
    reporter: [['list'], ['html', { outputFolder: 'results/report', open: 'never' }]],
    use: {
      baseURL: base,
      viewport: { width: 1920, height: 1080 },
      colorScheme: 'dark',
      trace: 'retain-on-failure',
      screenshot: 'only-on-failure',
      launchOptions: resolve ? { args: [`--host-resolver-rules=${resolve}`] } : {},
    },
    projects: [
      { name: 'sign-in', testDir: fileURLToPath(new URL('.', import.meta.url)), testMatch: 'sign-in.setup.mjs' },
      ...projects.map((p) => ({ ...p, dependencies: ['sign-in'] })),
    ],
  });
}
