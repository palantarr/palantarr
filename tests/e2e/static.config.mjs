// The Playwright config for what runs against the static demo, served beside
// it by serve-demo.mjs. Never run by verify, e2e or check.
import { fileURLToPath } from 'node:url';

import { defineConfig } from '@playwright/test';

/** The config for a folder's `testMatch`, its results in `results/<name>`,
 *  the demo served under `basePath`. */
export function staticConfig({ name, testMatch, basePath = '/', ...more }) {
  const port = Number(process.env.PORT || 18080);
  const base = `http://127.0.0.1:${port}${basePath}`;
  return defineConfig({
    testMatch,
    outputDir: fileURLToPath(new URL(`results/${name}`, import.meta.url)),
    retries: 0,
    forbidOnly: true,
    workers: 1,
    timeout: 60_000,
    expect: { timeout: 15_000 },
    reporter: [['list']],
    use: {
      baseURL: base,
      viewport: { width: 1920, height: 1080 },
      colorScheme: 'dark',
      screenshot: 'only-on-failure',
    },
    webServer: {
      command: `node ${fileURLToPath(new URL('serve-demo.mjs', import.meta.url))}`,
      env: { PORT: String(port), BASE_PATH: basePath },
      url: `${base}app.html`,
      reuseExistingServer: false,
    },
    ...more,
  });
}
