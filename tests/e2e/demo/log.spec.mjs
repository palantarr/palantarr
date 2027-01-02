// The Log (web/lib/log.js): what the server did, newest first, chosen among,
// held still and copied; each line whole at a desktop's and a phone's width;
// moved along by the arrows, as a pad's are.
import { test, expect } from '@playwright/test';

const LINES = '.log > .log-line';
const open = async (page) => {
  await page.goto('app.html?demo=1#log');
  await expect(page.locator(LINES).first()).toBeVisible();
};

/** The page with a server to follow: `window.server.says(batch)`, `.breaks(closed)`. */
async function withServer(page) {
  await page.addInitScript(() => {
    window.EventSource = class {
      static CLOSED = 2;
      constructor() {
        this.readyState = 0;
        window.server = {
          says: (batch) => this.onmessage({ data: JSON.stringify(batch) }),
          breaks: () => this.onerror(),
        };
      }
      close() { this.readyState = 2; }
    };
  });
  await page.route('**/lib/api.js*', async (route) => {
    const response = await route.fetch();
    const was = await response.text();
    const body = was.replace(/if \(isDemo\(\)\) \{\s+request\('\/log'\)/, "if (false) {\n request('/log')");
    expect(body).not.toBe(was);
    await route.fulfill({ response, body });
  });
  await page.goto('app.html?demo=1#log');
  await page.waitForFunction(() => window.server);
}
const entry = (id, message, more = {}) => ({ id, at: new Date(Date.UTC(2026, 11, 28, 9, 0, id)).toISOString(), level: 'warn', message, fields: {}, news: true, ...more });
const says = (page, whole, ...entries) => page.evaluate((b) => window.server.says(b), { began: '2026-12-28T08:00:00Z', whole, entries });

test('it opens from the sidebar on what matters, the newest first', async ({ page }) => {
  await page.goto('app.html?demo=1#home');
  await page.locator('.sidebar').getByRole('link', { name: 'Log', exact: true }).click();
  await expect(page.locator('main h1')).toHaveText('Log');
  await expect(page.locator(LINES).first()).toContainText("a library couldn't be read");
  await expect(page.locator(LINES).first()).toContainText('the folder did not answer in time');
  await expect(page.locator(LINES).last()).toContainText('palantarr-server');
  await expect(page.locator(LINES).filter({ hasText: 'plugin event published' })).toHaveCount(0);
  await expect(page.locator(LINES).filter({ hasText: 'default: plugin.install, plugin calendar' })).toHaveCount(1);
});

test('by level, by plugin and by words, and it says when nothing is like that', async ({ page }) => {
  await open(page);
  await page.getByLabel('Show', { exact: true }).selectOption('Warnings and errors');
  await expect(page.locator(LINES)).toHaveCount(2);
  await page.getByLabel('Plugin', { exact: true }).selectOption('demo-books');
  await expect(page.locator(LINES)).toHaveCount(1);
  await page.getByLabel('Show', { exact: true }).selectOption('Everything');
  await page.getByLabel('Find in the log').fill('EVENT published');
  await expect(page.locator(LINES)).toHaveCount(1);
  await page.getByLabel('Find in the log').fill('nothing like it');
  await expect(page.locator('main')).toContainText('Nothing in the log like that.');
});

test('live, held still while paused, and said when the server stops answering', async ({ page }) => {
  await withServer(page);
  await says(page, true);
  await expect(page.locator('main')).toContainText('Nothing logged yet.');
  await says(page, false, entry(1, 'one'));
  await expect(page.locator(LINES)).toHaveCount(1);
  await page.locator(LINES).focus();
  await says(page, false, entry(2, 'two'));
  await expect(page.locator(LINES)).toContainText(['two', 'one']);
  await expect(page.locator(LINES).last()).toBeFocused();
  await page.getByRole('button', { name: 'Pause' }).click();
  await says(page, false, entry(3, 'three'));
  await expect(page.getByRole('button', { name: 'Resume (1 new)' })).toBeVisible();
  await expect(page.locator(LINES)).toHaveCount(2);
  await page.getByRole('button', { name: /Resume/ }).click();
  await expect(page.locator(LINES)).toContainText(['three', 'two', 'one']);
  await page.evaluate(() => window.server.breaks());
  await expect(page.getByRole('status')).toContainText('trying again');
  await says(page, true, entry(1, 'after a restart'));
  await expect(page.locator(LINES)).toContainText(['after a restart']);
  await expect(page.locator(LINES)).toHaveCount(1);
});

test('what is copied is what is shown, a line each', async ({ page, context }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  await open(page);
  await page.getByLabel('Show', { exact: true }).selectOption('Errors');
  await page.getByRole('button', { name: 'Copy' }).click();
  await expect(page.getByText('Copied 1 line')).toBeVisible();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toMatch(/^2026-12-28T10:05:31Z {2}Error {2}.+ {2}a library couldn't be read \(error: /);
});

test('a log that cannot be had says so, and Retry asks again', async ({ page }) => {
  let broken = true;
  await page.route('**/demo/log.json', (route) => (broken ? route.fulfill({ status: 500, json: { error: 'no' } }) : route.continue()));
  await page.goto('app.html?demo=1#log');
  await expect(page.locator('main')).toContainText("Couldn't follow the log");
  broken = false;
  await page.getByRole('button', { name: 'Retry' }).click();
  await expect(page.locator(LINES).first()).toBeVisible();
});

test('the arrows move along its lines and back to what chooses them', async ({ page }) => {
  await open(page);
  await page.getByLabel('Show', { exact: true }).focus();
  await page.locator(LINES).first().focus();
  await page.keyboard.press('ArrowDown');
  await expect(page.locator(LINES).nth(1)).toBeFocused();
  await page.keyboard.press('ArrowUp');
  await page.keyboard.press('ArrowUp');
  await expect(page.locator('.log-by :focus')).toHaveCount(1);
});

for (const [width, height] of [[1920, 1080], [390, 844]]) {
  for (const colorScheme of ['light', 'dark']) {
    test(`every line is whole at ${width} wide, ${colorScheme}`, async ({ page }, info) => {
      await page.setViewportSize({ width, height });
      await page.emulateMedia({ colorScheme });
      await open(page);
      const spills = await page.locator(`${LINES}, ${LINES} *`).evaluateAll((nodes) => nodes
        .filter((n) => n.scrollWidth > n.clientWidth + 1 && getComputedStyle(n).display !== 'inline').map((n) => n.textContent));
      expect(spills).toEqual([]);
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
      await page.screenshot({ path: info.outputPath(`log-${width}-${colorScheme}.png`) });
    });
  }
}
