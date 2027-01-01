// The app in its own window on Windows, driven by its WebView's debugging
// port and started by windows-host.mjs on the machine. A failure keeps the
// window's page and the app's log beside each start's trace.
import { lookup } from 'node:dns/promises';

import { chromium, expect } from '@playwright/test';

import { Installed, START_MS, step } from './installed.mjs';

export class App extends Installed {
  constructor(host, testInfo) {
    super(testInfo);
    this.host = host;
    this.browser = null;
  }

  reset() {
    return this.host.ask('reset');
  }

  /** Starts the app: its window's page. */
  async attach() {
    const { port } = await step('the app starts', () => this.host.ask('start'));
    const at = `http://${this.host.address}:${port}`;
    const pages = () => fetch(`${at}/json/list`).then((r) => r.json(), () => []);
    await expect.poll(async () => (await pages()).filter((p) => p.type === 'page').map((p) => p.url), {
      message: 'the app\'s page, in its window', timeout: START_MS,
    }).toContainEqual(expect.stringMatching(/^https?:/));
    this.browser = await step('Playwright attaches to its page', () => chromium.connectOverCDP(at));
    return this.browser.contexts()[0].pages()[0];
  }

  async close() {
    await this.browser.close();
    this.browser = null;
    await this.host.ask('close');
  }

  /** Its window as the machine has it: `{ running, title, responding }`. */
  window() {
    return this.host.ask('window');
  }

  async evidence() {
    const { log } = await this.host.ask('log');
    const kept = [['app.log', 'text/plain', log]];
    if (this.page) kept.push(['window.png', 'image/png', await this.page.screenshot()]);
    return kept;
  }
}

/** The machine the app runs on, for every test of a worker. */
export async function device(use) {
  const [name, port] = process.env.E2E_WINDOWS_HOST.split(':');
  // By its address: a WebView's debugging port answers no other name.
  const { address } = await lookup(name, { family: 4 });
  await use({
    address,
    async ask(what) {
      const said = await fetch(`http://${address}:${port}/${what}`, { method: 'POST', headers: { authorization: `Bearer ${process.env.E2E_WINDOWS_TOKEN}` } });
      const answer = await said.json();
      if (!said.ok) throw new Error(`${what}: ${answer.error}`);
      return answer;
    },
  });
}
