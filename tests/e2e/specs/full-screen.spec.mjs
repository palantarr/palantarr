// What the app says while something is full screen: each kind of notice and
// dialog it has is over it, where the browser shows nothing else of the page.
import { test, expect } from '@palantarr/e2e';
import { DIALOG, HEADING, PALETTE, PALETTE_INPUT, TOAST } from './shell.selectors.mjs';

/** What fills the screen: a part of the page, or a viewer's frame. */
const FULL = {
  'a part of the page': () => document.querySelector('main').requestFullscreen(),
  'a frame': () => {
    const frame = document.body.appendChild(document.createElement('iframe'));
    return frame.requestFullscreen();
  },
};

/** Each kind: how it comes up, and what it is. */
const SAID = {
  'a toast': [() => import('/lib/dom.js').then((m) => { m.toast('Saved'); }), TOAST],
  'an error': [() => import('/lib/dom.js').then((m) => { m.toast('Not saved', true); }), `${TOAST}.err`],
  'a question': [() => import('/lib/dialogs.js').then((m) => { m.confirmDialog('Kestrel', 'Sure?'); }), DIALOG],
  'a prompt': [() => import('/lib/dialogs.js').then((m) => { m.promptDialog('Kestrel', 'Which?', 'this'); }), DIALOG],
  'a server that waits': [() => { document.querySelector('.waiting-bar').hidden = false; }, '.waiting-bar'],
  'a link nothing opened': [
    () => import('/lib/not-opened.js').then((m) => {
      m.watchNotOpened();
      dispatchEvent(new CustomEvent(m.NOT_OPENED, { detail: 'https://login.example.com/device' }));
    }),
    '#not-opened',
  ],
  'one there is none of yet': [() => {
    const bar = document.createElement('p');
    bar.id = 'another';
    bar.textContent = 'Another';
    bar.style.cssText = 'position: fixed; top: 0; z-index: 150';
    document.body.append(bar);
  }, '#another'],
};

/** Each button of those that have one, and what's left once it's pressed. */
const PRESSED = {
  'an error': ['Close', (page) => expect(page.locator(TOAST)).toBeHidden()],
  'a question': ['Cancel', gone(DIALOG)],
  'a prompt': ['Cancel', gone(DIALOG)],
  'a server that waits': ['Close', (page) => expect(page.locator('.waiting-bar')).toBeHidden()],
  'a link nothing opened': ['Close', gone('#not-opened')],
};

function gone(at) {
  return (page) => expect(page.locator(at)).toHaveCount(0);
}

/** `one` is seen: where it is, the screen isn't the same without it. */
async function isSeen(page, one, said) {
  await expect(one).toBeVisible();
  const clip = await one.boundingBox();
  const shown = await page.screenshot({ clip });
  await one.evaluate((node) => { node.style.opacity = '0'; });
  const without = await page.screenshot({ clip });
  await one.evaluate((node) => { node.style.opacity = ''; });
  expect(shown.equals(without), `${said} is seen`).toBe(false);
}

test.describe('In full screen', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/app.html#home');
    await expect(page.locator(HEADING).first()).toHaveText('Home');
  });

  for (const [what, fill] of Object.entries(FULL)) {
    for (const [name, [say, at]] of Object.entries(SAID)) {
      test(`${name} is seen over ${what}`, async ({ page }) => {
        await page.evaluate(fill);
        await page.evaluate(say);
        await isSeen(page, page.locator(at), name);
        expect(await page.evaluate(() => !!document.fullscreenElement), 'still full screen').toBe(true);
      });
    }
  }

  for (const [what, fill] of Object.entries(FULL)) {
    for (const [name, [button, left]] of Object.entries(PRESSED)) {
      test(`${name} is answered over ${what}, and nothing is left over that`, async ({ page }) => {
        await page.evaluate(fill);
        const [say, at] = SAID[name];
        await page.evaluate(say);
        await page.locator(at).getByRole('button', { name: button, exact: true }).click();
        await left(page);
        expect(await page.evaluate(() => !!document.fullscreenElement), 'still full screen').toBe(true);
        await expect(page.locator(':modal:not(:fullscreen)')).toHaveCount(0);
      });
    }
  }

  test('Every notice with a button is one of those pressed here', async ({ page }) => {
    for (const [name, [say, at]] of Object.entries(SAID)) {
      await page.evaluate(FULL['a frame']);
      await page.evaluate(say);
      await expect(page.locator(at)).toBeVisible();
      expect(await page.locator(at).getByRole('button').count() > 0, name).toBe(name in PRESSED);
      await page.reload();
      await expect(page.locator(HEADING).first()).toHaveText('Home');
    }
  });

  test('A server that waits is reloaded from, or put away until it has answered', async ({ page }) => {
    let answer;
    // Home's own requests: answered late on this clock, they'd change the bar.
    const asked = new Set();
    page.on('request', (r) => { if (r.resourceType() !== 'eventsource') asked.add(r); });
    for (const over of ['requestfinished', 'requestfailed']) page.on(over, (r) => asked.delete(r));
    await page.route('**/never', (route) => new Promise((done) => { answer = () => route.fulfill({ body: '' }).then(done); }));
    await page.clock.install();
    const branding = page.waitForResponse('**/api/v1/branding');
    await page.reload();
    await branding;
    await expect(page.locator(HEADING).first()).toHaveText('Home');
    const wait = () => page.evaluateHandle(() => ({
      done: import('/lib/waiting.js').then((m) => m.watched('never', fetch('/never'))),
    }));
    const bar = page.locator('.waiting-bar');
    const waitedLong = () => expect.poll(async () => { await page.clock.runFor(11_000); return bar.isVisible(); }).toBe(true);
    await expect.poll(() => [...asked].map((r) => r.url())).toEqual([]);
    await page.evaluate(FULL['a frame']);
    const pending = await wait();
    await waitedLong();
    await bar.getByRole('button', { name: 'Close' }).click();
    await page.clock.runFor(5_000);
    await expect(bar).toBeHidden();
    await answer();
    await pending.evaluate((h) => h.done);
    await wait();
    await waitedLong();
    const reloaded = page.waitForEvent('load');
    await bar.getByRole('button', { name: 'Reload' }).click();
    await reloaded;
  });

  test('A prompt under a notice is answered once that is closed', async ({ page }) => {
    await page.evaluate(FULL['a frame']);
    await page.evaluate(SAID['a prompt'][0]);
    await page.evaluate(SAID['a server that waits'][0]);
    await page.locator('.waiting-bar').getByRole('button', { name: 'Close' }).click();
    const text = page.locator(DIALOG).getByRole('textbox');
    await expect(text).toBeFocused();
    await text.fill('that');
    await page.locator(DIALOG).getByRole('button', { name: 'Cancel' }).click();
    await expect(page.locator(DIALOG)).toHaveCount(0);
  });

  test('One with a button that full screen would leave dead ends full screen', async ({ page }) => {
    await page.evaluate(FULL['a frame']);
    await page.evaluate(() => {
      const bar = document.createElement('p');
      bar.id = 'another';
      bar.style.cssText = 'position: fixed; top: 0; z-index: 150';
      const press = document.createElement('button');
      press.textContent = 'Retry';
      press.onclick = () => bar.remove();
      bar.append(press);
      document.body.append(bar);
    });
    await page.locator('#another').getByRole('button').click();
    await expect(page.locator('#another')).toHaveCount(0);
    expect(await page.evaluate(() => !!document.fullscreenElement)).toBe(false);
  });

  test('An error is over a dialog, whichever came first, and both work', async ({ page }) => {
    const error = page.locator(TOAST);
    const closed = async () => {
      await error.getByRole('button', { name: 'Close' }).click();
      await expect(error).toBeHidden();
    };
    await page.evaluate(FULL['a frame']);
    await page.evaluate(SAID['an error'][0]);
    await page.evaluate(SAID['a prompt'][0]);
    await isSeen(page, error, 'the error');
    await closed();
    const prompt = page.locator(DIALOG);
    await prompt.getByRole('textbox').click();
    await page.keyboard.press('ControlOrMeta+a');
    await page.keyboard.type('that');
    await expect(prompt.getByRole('textbox')).toHaveValue('that');
    await page.evaluate(SAID['an error'][0]);
    await isSeen(page, error, 'an error after it');
    await closed();
    await prompt.getByRole('button', { name: 'Cancel' }).click();
    await expect(prompt).toHaveCount(0);
  });

  test('What was up before is still seen in it, and after it all is as it was', async ({ page }) => {
    await page.keyboard.press('ControlOrMeta+k');
    await expect(page.locator(PALETTE_INPUT)).toBeFocused();
    await page.evaluate(FULL['a frame']);
    await isSeen(page, page.locator(PALETTE), 'the palette');
    await expect(page.locator(PALETTE_INPUT)).toBeFocused();
    await page.evaluate(() => document.exitFullscreen());
    await expect(page.locator('[popover], :modal')).toHaveCount(0);
    await isSeen(page, page.locator(PALETTE), 'the palette, after');
    await page.keyboard.press('Escape');
    await expect(page.locator(PALETTE)).toHaveCount(0);
  });
});
