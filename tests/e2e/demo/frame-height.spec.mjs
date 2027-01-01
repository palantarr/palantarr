// A plugin's frame is as tall as its content, however late the browser tells
// its size, and also when it grew while nobody saw the page: behind another
// tab a browser draws nothing, so what only drawing tells (a ResizeObserver,
// an animation frame) isn't told.
//
// Playwright keeps every page it opens as if in front, so the hidden page's
// tabs are opened in its browser over the browser's own protocol.
import { test as base, chromium, expect } from '@playwright/test';

import { cutOff } from '../cut.mjs';
import { find } from './opening.mjs';

/** `open(url, first)`: a tab at `url`, in front, `first` run before its page;
 *  its `run(expression)` answers with the expression's value. */
const test = base.extend({
  // eslint-disable-next-line no-empty-pattern
  open: async ({}, use, { parallelIndex }) => {
    const port = 9333 + parallelIndex;
    const browser = await chromium.launch({ channel: 'chromium', args: [`--remote-debugging-port=${port}`] });
    const { webSocketDebuggerUrl } = await (await fetch(`http://127.0.0.1:${port}/json/version`)).json();
    const socket = new WebSocket(webSocketDebuggerUrl);
    await new Promise((resolve, reject) => { socket.onopen = resolve; socket.onerror = reject; });
    const answers = new Map();
    socket.onmessage = ({ data }) => { const { id, result, error } = JSON.parse(data); answers.get(id)?.(error ? { error } : result); };
    const send = async (method, params = {}, sessionId = undefined) => {
      const id = answers.size + 1;
      const answer = await new Promise((resolve) => { answers.set(id, resolve); socket.send(JSON.stringify({ id, method, params, sessionId })); });
      if (answer.error) throw new Error(`${method}: ${answer.error.message}`);
      return answer;
    };
    await use(async (url, first = '') => {
      const { targetId } = await send('Target.createTarget', { url: 'about:blank' });
      const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true });
      const to = (method, params) => send(method, params, sessionId);
      await to('Page.enable');
      await to('Emulation.setDeviceMetricsOverride', { width: 1024, height: 768, deviceScaleFactor: 1, mobile: false });
      await to('Page.addScriptToEvaluateOnNewDocument', { source: first });
      await to('Page.navigate', { url });
      return {
        run: async (expression) => {
          const { result, exceptionDetails } = await to('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
          if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
          return result.value;
        },
        show: () => send('Target.activateTarget', { targetId }),
      };
    });
    socket.close();
    await browser.close();
  },
});

/** In the page: plugins' screens framed, and what's read from an address
 *  with `path` in it held until `release()`. */
const held = (path) => `if (top === self) {
  const ask = window.fetch;
  const held = new Promise((resolve) => { window.release = resolve; });
  window.fetch = async (...args) => {
    const url = String(args[0] && args[0].url || args[0]);
    if (url.includes('${path}')) await held;
    const res = await ask(...args);
    if (!url.endsWith('/contributions.json')) return res;
    return new Response(JSON.stringify({ ...(await res.json()), in_app: [] }), { status: 200, headers: { 'content-type': 'application/json' } });
  };
}`;

test('a frame has its height with nothing told by a ResizeObserver, also once an image in it loads', async ({ page }) => {
  await page.addInitScript(() => { if (top !== self) window.ResizeObserver = class { observe() {} unobserve() {} disconnect() {} }; });
  await page.route('**/demo/contributions.json', async (route) => {
    const response = await route.fetch();
    await route.fulfill({ response, json: { ...(await response.json()), in_app: [] } });
  });
  const panel = await find(page, 'Super Tilt Bro');
  await expect(panel.frameLocator('.inspector-actions iframe').getByRole('button', { name: 'Follow', exact: true })).toBeVisible();
  await expect.poll(() => cutOff(page)).toEqual([]);

  const shown = panel.locator('.inspector-actions iframe').first();
  const before = (await shown.boundingBox()).height;
  await shown.contentFrame().locator('body').evaluate((body) => {
    const image = new Image();
    image.style.display = 'block';
    body.append(image);
    image.src = `data:image/svg+xml,${encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="40" height="90"/>')}`;
  });
  await expect.poll(async () => (await shown.boundingBox()).height).toBeGreaterThanOrEqual(before + 90);

  // Nor when only its load tells of it: a rule put in a sheet changes no node.
  await shown.contentFrame().locator('body').evaluate((body) => {
    const sheet = new CSSStyleSheet();
    sheet.replaceSync('body { padding-bottom: 200px !important }');
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
    body.querySelector('img').dispatchEvent(new Event('load'));
  });
  await expect.poll(async () => (await shown.boundingBox()).height).toBeGreaterThanOrEqual(before + 90 + 150);
});

/** `page`'s frame `at` (an expression) given what it waited for once another
 *  tab is in front: as tall as it is when next seen. */
async function grownUnseen(open, page, at) {
  await expect.poll(() => page.run(`${at} && ${at}.style.height`).catch(() => false)).toBeTruthy();
  const height = () => page.run(`${at}.getBoundingClientRect().height`);

  await open('about:blank');
  expect(await page.run('document.visibilityState')).toBe('hidden');
  const before = await height();
  await page.run('release()');
  await expect.poll(height, { message: 'told while hidden' }).toBeGreaterThan(before);
  let hidden = null;
  await expect.poll(async () => { const was = hidden; hidden = await height(); return hidden === was; }, { message: 'settled while hidden', intervals: [500] }).toBe(true);

  await page.show();
  await expect.poll(() => page.run('document.visibilityState')).toBe('visible');
  await page.run('new Promise((drawn) => requestAnimationFrame(() => requestAnimationFrame(drawn)))');
  expect(hidden, 'the height it has once seen').toBe(await height());
}

test("a title's actions have their height, come while the page was behind another tab", async ({ open, baseURL }) => {
  const page = await open(`${baseURL}app.html?demo=1#home`, held('plugins-palantarr-requests-app-'));
  const there = (expression) => expect.poll(() => page.run(expression).catch(() => false)).toBeTruthy();
  // Its button is there before what it does is.
  await there(`document.querySelector('#palette input') || document.querySelector('#search-btn')?.click()`);
  await page.run(`(() => { const i = document.querySelector('#palette input'); i.value = 'Super Tilt Bro'; i.dispatchEvent(new Event('input', { bubbles: true })); })()`);
  const row = `[...document.querySelectorAll('#palette .palette-item:not(.palette-all)')].find((r) => r.textContent.includes('Super Tilt Bro'))`;
  await there(row);
  await page.run(`${row}.click()`);
  await grownUnseen(open, page, `document.querySelector('.inspector-actions iframe')`);
});

test('the library has its height, its titles come while the page was behind another tab', async ({ open, baseURL }) => {
  const page = await open(`${baseURL}app.html?demo=1#view?plugin=library&id=library`, held('/demo/library.json'));
  await grownUnseen(open, page, `document.querySelector('main iframe.plugin-frame')`);
});
