// A plugin's framed screen reached by an arrow while its frame is still
// loading (web/lib/frame.js, web/lib/spatial.js): it shows it has the focus,
// and its first control takes it once drawn.
import { test, expect } from '@playwright/test';

for (const [plugin, id] of [['library', 'library'], ['palantarr-requests', 'mine']]) {
  test(`an arrow into ${plugin}'s frame before it has loaded goes on inside once it has`, async ({ page }) => {
    await page.route('**/demo/contributions.json', async (route) => {
      const response = await route.fetch();
      await route.fulfill({ response, json: { ...(await response.json()), in_app: [] } });
    });
    let load;
    const held = new Promise((resolve) => { load = resolve; });
    await page.route('**/frame.html*', async (route) => { await held; await route.continue(); });
    await page.goto(`app.html?demo=1#view?plugin=${plugin}&id=${id}`);
    const frame = page.locator('main iframe.plugin-frame');
    await expect(frame).toBeVisible();
    await page.locator('.sidebar a:visible').first().focus();
    await expect(async () => {
      await page.keyboard.press('ArrowRight');
      await expect(frame).toBeFocused({ timeout: 100 });
    }).toPass();
    load();
    const inside = frame.contentFrame().locator(':focus');
    await expect(inside).toHaveCount(1);
    expect(await inside.evaluate((node) => getComputedStyle(node).outlineStyle !== 'none' || getComputedStyle(node).boxShadow !== 'none')).toBe(true);
  });
}
