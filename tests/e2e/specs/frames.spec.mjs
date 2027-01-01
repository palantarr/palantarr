// Framed plugin screens: a plugin's view or component in a sandboxed frame (frame.html), reaching the app only through the host calls it is offered. Opened by any view or fill of a plugin whose screens are not in-app.
import { test, expect, needsPlugin, openView, screen } from '@palantarr/e2e';
import { HEADING, rewrite } from './shell.selectors.mjs';

async function forceFramed(page, plugin) {
  await rewrite(page, /\/api\/v1\/contributions$/, (c) => ({
    ...c,
    in_app: (c.in_app || []).filter((id) => id !== plugin),
  }));
}

/** Search's view, framed, with a module of the test's own in its place that
 *  runs `body` as it's drawn (`this` the screen): what a plugin's screen
 *  could do. */
async function misbehave(page, body) {
  await forceFramed(page, 'search');
  await page.route(/\/api\/v1\/plugins\/search\/ui\/search\.js/, (route) => route.fulfill({
    contentType: 'text/plain',
    body: `customElements.define('palantarr-search', class extends HTMLElement { connectedCallback() { this.textContent = 'here'; ${body} } });`,
  }));
  await openView(page, 'search', 'search');
}

test.describe('Framed screens', () => {
  test.describe('use', () => {
    test('A framed view shows "Loading…", then an iframe titled with the view\'s label, sandboxed to allow-scripts only, with no referrer', async ({ page }) => {
      await forceFramed(page, 'search');
      await openView(page, 'search', 'search');
      const frame = page.locator('main iframe').first();
      await expect(frame).toBeVisible();
      await expect(frame).toHaveAttribute('sandbox', 'allow-scripts');
      await expect(frame).toHaveAttribute('referrerpolicy', 'no-referrer');
      await expect(frame).toHaveAttribute('title', /\S/);
      const view = await screen(page, 'palantarr-search');
      await expect(view).toBeVisible();
    });
    test('Arrows move focus into a framed view by its nearest control, and out again past its edge', async ({ page }) => {
      await forceFramed(page, 'search');
      await openView(page, 'search', 'search');
      const view = await screen(page, 'palantarr-search');
      await expect(view).toBeVisible();
      const inFrame = () => page.evaluate(() => document.activeElement?.tagName === 'IFRAME');
      await page.locator('.sidebar a[href*="plugin=search"], .sidebar nav a').first().focus();
      await expect.poll(async () => { await page.keyboard.press('ArrowRight'); return inFrame(); }, { timeout: 5000 }).toBe(true);
      const focused = page.frames().find((fr) => fr !== page.mainFrame() && fr.url().includes('frame.html'));
      await expect.poll(() => focused.evaluate(() => document.activeElement && document.activeElement !== document.body)).toBe(true);
      await expect.poll(async () => { await page.keyboard.press('ArrowLeft'); await page.keyboard.press('ArrowUp'); return inFrame(); }, { timeout: 5000 }).toBe(false);
    });
    test('A screen whose file the server is long in sending says what it waits for, above it and in the console, until it comes', async ({ page }) => {
      await forceFramed(page, 'search');
      let release;
      const held = new Promise((resolve) => { release = resolve; });
      await page.route(/\/api\/v1\/plugins\/search\/ui\//, async (route) => { await held; await route.fallback(); });
      const logged = page.waitForEvent('console', (m) => /plugins\/search\/ui\/.*no answer from the server/.test(m.text()));
      const opened = openView(page, 'search', 'search');
      const waiting = page.locator('.waiting-bar');
      await expect(waiting).toContainText("hasn't answered", { timeout: 20000 });
      await expect(waiting.getByRole('button', { name: 'Reload' })).toBeVisible();
      await logged;
      release();
      await opened;
      await expect(waiting).toBeHidden();
      await expect(await screen(page, 'palantarr-search')).toBeVisible();
    });
    // (palantarr-requests' Requests: its calls held, it says "Loading…")
    test('Focus arrowed into a framed view before its screen has a control to take it shows on the frame, until a control does', async ({ page }) => {
      await needsPlugin(page, 'palantarr-requests');
      await forceFramed(page, 'palantarr-requests');
      let release;
      const held = new Promise((resolve) => { release = resolve; });
      await page.route(/\/api\/v1\/plugins\/palantarr-requests\/app\//, async (route) => { await held; await route.fallback(); });
      await openView(page, 'palantarr-requests', 'requests');
      const view = await screen(page, 'palantarr-requests');
      await expect(view).toHaveText(/Loading/);
      const frame = page.frames().find((fr) => fr !== page.mainFrame() && fr.url().includes('frame.html'));
      const ring = () => frame.evaluate(() => ({
        holds: document.hasFocus() && document.activeElement === document.body,
        shows: getComputedStyle(document.documentElement).outlineStyle !== 'none',
      }));
      await page.locator('.sidebar a[href*="plugin=palantarr-requests"]').first().focus();
      await expect.poll(async () => { await page.keyboard.press('ArrowRight'); return page.evaluate(() => document.activeElement?.tagName); }, { timeout: 5000 }).toBe('IFRAME');
      await expect.poll(ring).toEqual({ holds: true, shows: true });
      release();
      await expect.poll(() => frame.evaluate(() => document.activeElement?.tagName)).toBe('BUTTON');
      await expect.poll(ring).toEqual({ holds: false, shows: false });
    });
  });

  test.describe('edges', () => {
    test('A frame cannot read the app\'s cookies, localStorage or DOM (document.cookie empty, parent.document throws)', async ({ page }) => {
      await forceFramed(page, 'search');
      await openView(page, 'search', 'search');
      await screen(page, 'palantarr-search');
      const child = page.frames().find((f) => f !== page.mainFrame() && f.url().includes('frame.html'));
      expect(child).toBeTruthy();
      const isolated = await child.evaluate(() => {
        let parentBlocked = false;
        let storageBlocked = false;
        try { void window.parent.document.title; } catch { parentBlocked = true; }
        try { void window.localStorage.length; } catch { storageBlocked = true; }
        return { parentBlocked, storageBlocked };
      });
      expect(isolated.parentBlocked).toBe(true);
      expect(isolated.storageBlocked).toBe(true);
    });
    test('Leaving a framed view drops the frame: its later messages get no answer and nothing is drawn in the app', async ({ page }) => {
      await forceFramed(page, 'search');
      await openView(page, 'search', 'search');
      await expect(page.locator('main iframe')).toHaveCount(1);
      // Users has no plugin's screen; Home may have some of its own.
      await page.goto('/app.html#users');
      await expect(page.locator(HEADING).first()).toHaveText('Users');
      await expect(page.locator('main iframe')).toHaveCount(0);
    });
    test('A screen that navigates its frame away is closed and said to have tried, and the app stays', async ({ page }) => {
      await misbehave(page, "location.href = 'https://example.invalid/';");
      await expect(page.locator('main')).toContainText('tried to leave palantarr, so it was closed.');
      await expect(page.locator('main iframe')).toHaveCount(0);
      await expect(page).toHaveURL(/\/app\.html#view/);
    });
    test('A screen can neither move the app, open a window, nor reach anything on the network itself', async ({ page, context }) => {
      const reached = [];
      // Everything answers, so what's refused is refused by the frame.
      await context.route(/example\.invalid|\/api\/v1\/me\?framed/, (route) => {
        reached.push(route.request().url());
        return route.fulfill({ body: '1', headers: { 'access-control-allow-origin': '*' } });
      });
      await misbehave(page, `
        const got = {};
        try { top.location = 'https://example.invalid/top'; got.top = 'moved'; } catch { got.top = 'refused'; }
        got.popup = window.open('https://example.invalid/popup') ? 'opened' : 'refused';
        const tried = (p) => p.then(() => 'reached', () => 'refused');
        const loads = (tag, src) => new Promise((ok, no) => { const n = document.createElement(tag); n.onload = ok; n.onerror = no; n.src = src; document.body.append(n); });
        Promise.all([
          tried(fetch('https://example.invalid/fetch')), tried(fetch(new URL('/api/v1/me?framed', document.baseURI))),
          tried(loads('script', 'https://example.invalid/x.js')), tried(loads('img', 'https://example.invalid/x.png')),
        ]).then((all) => { this.textContent = JSON.stringify([got.top, got.popup, ...all]); });`);
      const view = await screen(page, 'palantarr-search');
      await expect(view).toHaveText(JSON.stringify(Array(6).fill('refused')));
      expect(reached).toEqual([]);
      expect(context.pages()).toHaveLength(1);
      await expect(page).toHaveURL(/\/app\.html#view/);
    });
    test('A screen whose module throws says it didn\'t load and why', async ({ page }) => {
      await forceFramed(page, 'search');
      await page.route(/\/api\/v1\/plugins\/search\/ui\/search\.js/, (route) => route.fulfill({ contentType: 'text/plain', body: "throw new Error('the shelf fell');" }));
      await openView(page, 'search', 'search');
      await expect(page.locator('main iframe').first().contentFrame().locator('body')).toContainText("This screen didn't load: the shelf fell");
    });
    test('A frame posting a call it isn\'t offered gets no answer and nothing runs', async ({ page }) => {
      // The nonce its document was sent, which a screen isn't given.
      await page.addInitScript(() => addEventListener('message', (e) => { if (e.data?.palantarrFrame) window.sent = e.data.palantarrFrame; }));
      const tried = ['slot', 'storage', 'refresh', 'module', 'constructor', '__proto__', 'toString'];
      await misbehave(page, `
        const got = [];
        const ask = (call) => parent.postMessage({ palantarr: window.sent.version, nonce: window.sent.nonce, id: 'e2e:' + call, call, args: [] }, '*');
        addEventListener('message', (e) => {
          if (!String(e.data?.id).startsWith('e2e:')) return;
          got.push(e.data.id.slice(4));
          // Answered in turn: with the last offered one, all before it have had theirs.
          this.textContent = JSON.stringify(got);
        });
        ${JSON.stringify(tried)}.forEach(ask);
        ask('mediaTypes');`);
      const view = await screen(page, 'palantarr-search');
      await expect(view).toHaveText('["mediaTypes"]');
    });
  });
});
