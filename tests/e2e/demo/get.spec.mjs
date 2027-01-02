// Where people get the app (/get/), its server's answers faked: what each
// platform says with an app the server fetched, one under way, one that
// couldn't be, and none.
import { test, expect } from '@playwright/test';

const kept = { file: 'palantarr_1.2.0_arm64.apk', arch: 'arm64', version: '1.2.0', size: 46_000_000, sha256: 'ab'.repeat(32) };
const ANDROID = 'Mozilla/5.0 (Linux; Android 16; Pixel 9) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0 Mobile Safari/537.36';

/** /get/ of a server answering `clients`, each time the next. */
async function opened(page, ...clients) {
  const errors = [];
  page.on('pageerror', (err) => errors.push(err.message));
  await page.route('**/get/files.json', (route) => route.fulfill({ json: { files: [] } }));
  await page.route('**/get/clients.json', (route) => {
    const now = clients.length > 1 ? clients.shift() : clients[0];
    return route.fulfill(now ? { json: { clients: now } } : { status: 502 });
  });
  await page.goto('get/index.html');
  return errors;
}

const section = (page, name) => page.locator('#apps section').filter({ has: page.getByRole('heading', { name }) });

/** Nothing wider than its screen. */
const fits = (page) => expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBeLessThanOrEqual(0);

for (const [device, viewport, userAgent] of [['a phone', { width: 390, height: 844 }, ANDROID], ['a desktop', { width: 1280, height: 800 }]]) {
  test.describe(`on ${device}`, () => {
    test.use({ viewport, ...(userAgent ? { userAgent } : {}) });

    test('with none turned on, each platform says so, and which setting offers it', async ({ page }, info) => {
      const errors = await opened(page, []);
      for (const [name, setting] of [['Android', 'ANDROID'], ['Linux', 'LINUX'], ['Windows', 'WINDOWS'], ['Mac', 'MACOS']]) {
        await expect(section(page, name)).toContainText("There's no file for");
        await expect(section(page, name)).toContainText(`PALANTARR_CLIENT_${setting}_ENABLED=true`);
      }
      await expect(page.locator('#apps').getByRole('link')).toHaveCount(0);
      await fits(page);
      await info.attach('none', { body: await page.screenshot({ fullPage: true, path: info.outputPath('none.png') }), contentType: 'image/png' });
      expect(errors).toEqual([]);
    });

    test('one fetched is a download, one that failed says why', async ({ page }, info) => {
      await opened(page, [
        { client: 'android', now: 'ready', kept },
        { client: 'windows', now: 'failed', why: 'its source answered 404 Not Found', kept: null },
      ]);
      const link = section(page, 'Android').getByRole('link', { name: 'Download for Android' });
      await expect(link).toHaveAttribute('href', 'clients/android');
      await expect(section(page, 'Android')).toContainText(kept.sha256);
      await expect(section(page, 'Windows')).toContainText('404 Not Found');
      await expect(section(page, 'Windows')).not.toContainText("There's no file");
      await fits(page);
      await page.screenshot({ fullPage: true, path: info.outputPath('fetched.png') });
    });
  });
}

test('one under way says how far it is, then is there by itself', async ({ page }) => {
  await opened(page, [{ client: 'android', now: 'fetching', got: 12e6, of: 46e6, kept: null }], [{ client: 'android', now: 'ready', kept }]);
  await expect(section(page, 'Android')).toContainText('12 MB of 46 MB');
  await expect(section(page, 'Android').getByRole('link')).toBeVisible({ timeout: 15_000 });
});

test('a server that does not answer is said, and can be asked again', async ({ page }) => {
  await opened(page, null, [{ client: 'android', now: 'ready', kept }]);
  await expect(page.getByRole('alert')).toContainText('the server answered 502');
  await expect(page.locator('#apps')).not.toContainText("There's no file");
  await page.getByRole('button', { name: 'Try again' }).click();
  await expect(section(page, 'Android').getByRole('link')).toBeVisible();
  await expect(page.getByRole('alert')).toHaveCount(0);
});
