// The installed app, as every journey drives it: started on a device with
// no data of the app's, set up, stopped and started again. What a device is
// (android.mjs, windows.mjs) says how each of those is done there.
import { writeFile } from 'node:fs/promises';

import { test as base, expect } from '@playwright/test';

/** How long the app has to start, and its page to do what's asked. */
export const START_MS = 60_000;
export const ACTION_MS = 15_000;

export class Installed {
  constructor(testInfo) {
    this.testInfo = testInfo;
    /** Its window's page, while the app runs. */
    this.page = null;
    this.traces = [];
    /** What the page logged as an error, in every start. */
    this.errors = [];
  }

  // A device's own: reset() as just installed, attach() starts it and gives
  // its page, close() ends it as its user would, evidence() what it has to
  // say after a failure, as [name, content type, contents].

  /** What `asked` of the device comes to: Playwright has no timeout for it. */
  async within(what, asked) {
    let waited;
    const late = new Promise((_, reject) => {
      waited = setTimeout(() => reject(new Error(`no answer from the device in ${ACTION_MS / 1000} s: ${what}`)), ACTION_MS);
    });
    try {
      return await Promise.race([asked, late]);
    } finally {
      clearTimeout(waited);
    }
  }

  async start() {
    this.page = await this.attach();
    this.page.setDefaultTimeout(ACTION_MS);
    // The device's own light or dark: Playwright shows every page a light one otherwise.
    await this.page.emulateMedia({ colorScheme: null });
    this.page.on('console', (m) => { if (m.type() === 'error') this.errors.push(m.text()); });
    await this.page.context().tracing.start({ screenshots: true, snapshots: true });
  }

  async stop() {
    if (!this.page) return;
    const trace = this.testInfo.outputPath(`start-${this.traces.length + 1}.zip`);
    await this.page.context().tracing.stop({ path: trace });
    this.traces.push(trace);
    this.page = null;
    await this.close();
  }

  async restart() {
    await this.stop();
    await this.start();
  }

  /** What the app is, chosen as setup's end does, without setup: for what
   *  comes after it. */
  async setUpAs(choice) {
    await expect(this.page.locator('.setup')).toBeVisible();
    await this.page.evaluate(async (wants) => {
      const { chooseDevice } = await import('/lib/device.js');
      await chooseDevice(wants);
    }, choice);
    await this.restart();
  }

  /** What the device shows and logged, as `<when>-...`. */
  async keep(when) {
    for (const [name, contentType, said] of await this.evidence()) {
      const file = this.testInfo.outputPath(`${when}-${name}`);
      await writeFile(file, said);
      await this.testInfo.attach(`${when}-${name}`, { path: file, contentType });
    }
  }

  /** What a failure is read by. */
  async keepEvidence() {
    await this.keep('failed');
    await this.stop();
    for (const trace of this.traces) await this.testInfo.attach('trace', { path: trace, contentType: 'application/zip' });
  }
}

/** `app` for a test: started as just installed, and stopped after it. */
export async function installed(app, use, testInfo) {
  try {
    await app.reset();
    await app.start();
  } catch (e) {
    // A device that stopped answering has no evidence to give either.
    await app.keep('failed').catch((none) => { e.message += `\nNor its evidence: ${none.message}`; });
    throw e;
  }
  await use(app);
  if (testInfo.status !== testInfo.expectedStatus) await app.keepEvidence();
  else await app.stop();
}

export const step = base.step;
