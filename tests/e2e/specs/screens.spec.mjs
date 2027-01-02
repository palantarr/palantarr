// Every screen: what holds for each view, report and home widget the stack offers, read from /api/v1/contributions, for each user. Opened by walking the contributions, not by a person.
// The walks are one test per user, a step per screen with soft checks, so one run names every screen that fails.
import { test, expect, watchErrors } from '@palantarr/e2e';
import { SIZES, cutAtSizes } from '../cut.mjs';
import { FRAME, HEADING, NOTICE, NOT_OFFERED, SIDEBAR, byTypeLinks, loadingIn, viewLink } from './screens.selectors.mjs';
import { INSPECTOR, rewrite } from './shell.selectors.mjs';

/** A screen settles within this; a frame says it didn't start after 10 s. */
const SETTLE_MS = 15_000;
const soft = expect.configure({ soft: true });

/** The screens `page`'s user is offered: each view, a by-type one once per
 *  type the sidebar lists it for. */
async function offered(page) {
  const res = await page.request.get('/api/v1/contributions');
  expect(res.ok(), 'contributions').toBe(true);
  const { views } = await res.json();
  await page.goto('/app.html#home');
  await expect(page.locator(SIDEBAR)).toBeVisible();
  const screens = [];
  for (const v of views) {
    const plain = { name: `${v.plugin}/${v.id}`, hash: `#view?${new URLSearchParams({ plugin: v.plugin, id: v.id })}` };
    if (!v.by_media_type) { screens.push(plain); continue; }
    // The sidebar lists a view's types once it has drawn the view itself.
    await page.locator(viewLink(v.plugin, v.id)).first().waitFor().catch(() => {});
    const hrefs = await page.locator(byTypeLinks(v.plugin, v.id)).evaluateAll((as) => as.map((a) => a.getAttribute('href')));
    if (!hrefs.length) screens.push(plain);
    for (const href of hrefs) {
      const type = new URLSearchParams(href.split('?')[1]).get('type');
      screens.push({ name: `${v.plugin}/${v.id} (${type})`, hash: href.slice(href.indexOf('#')) });
    }
  }
  return screens;
}

/** Opens `hash` on `page` and checks it the way every screen is held to:
 *  its heading, every frame started, nothing left loading, no notice, and
 *  nothing in `errors` from opening it. */
async function opensCleanly(page, errors, hash) {
  // A fresh document each time: a hash change alone keeps the last screen's
  // requests running, and what they do then would be blamed on this one.
  await page.goto('about:blank');
  const before = errors.list().length;
  await page.goto(`/app.html${hash}`);
  await expect.soft(page.locator(HEADING).first(), 'a heading').toBeVisible();
  await expect.soft(page.getByRole('heading', { name: NOT_OFFERED }), 'offered').toHaveCount(0);
  await drawn(page, soft);
  const notices = [];
  for (const f of page.frames()) notices.push(...await f.locator(NOTICE).allInnerTexts().catch(() => []));
  // One nobody has set up on this stack says so, as it should.
  const wrong = notices.filter((said) => said.split('\n').some((line) => !/ isn't set up yet/.test(line)));
  expect.soft(wrong, 'notices').toEqual([]);
  expect.soft(errors.list().slice(before), 'errors').toEqual([]);
}

/** Waits, checking by `check` (`expect`, or a soft one), until `page`'s
 *  screen has drawn: every frame started, nothing still loading. */
async function drawn(page, check) {
  // The app says what it's loading (`Loading My requests…`) until a screen's
  // frame, or the screen, is in the page.
  await check.poll(() => stillLoading(page.mainFrame()), { message: 'nothing still loading', timeout: SETTLE_MS }).toEqual([]);
  for (const frame of await page.locator(FRAME).all()) {
    await check(frame, 'its frame started (reported a height)').toHaveAttribute('style', /height:\s*\d/, { timeout: SETTLE_MS });
  }
  await check.poll(async () => {
    const loading = [];
    for (const f of page.frames()) loading.push(...await stillLoading(f));
    return loading;
  }, { message: 'nothing still loading', timeout: SETTLE_MS }).toEqual([]);
}

/** What in `frame` still says it's loading, by the card or screen it's in. */
function stillLoading(frame) {
  return loadingIn(frame).evaluateAll((els) => els.map((e) => {
    const box = e.closest('[class*="card"], [class*="widget"], section') || e.parentElement;
    return `${location.pathname}: ${(box.textContent || '').trim().slice(0, 80)}`;
  })).catch(() => []);
}

/** Walks every screen `page`'s user is offered, a step each. */
async function walk(page, errors) {
  test.setTimeout(15 * 60_000);
  const elsewhere = [];
  const own = new URL((await page.request.get('/app.html')).url()).host;
  page.on('request', (r) => { const to = new URL(r.url()); if (/^http/.test(to.protocol) && to.host !== own) elsewhere.push(r.url()); });
  for (const s of await offered(page)) {
    await test.step(s.name, () => opensCleanly(page, errors, s.hash));
  }
  expect.soft(elsewhere, 'requests to another host, frames included').toEqual([]);
}

/** How many arrows a keyboard walk presses on a screen. */
const KEY_STEPS = 8;

/** Controls that keep Down for themselves (spatial.js's `keepsArrow`):
 *  the walk stops there, so it never changes a value. */
const KEEPS_DOWN = 'textarea, [contenteditable="true"], [contenteditable=""], select[multiple], select[size]:not([size="1"]),'
  + ' input[type=number], input[type=date], input[type=datetime-local], input[type=month], input[type=time], input[type=week], input[type=color]';

/** Where focus is on `page`: in the sidebar, the screen (main, or a
 *  frame in it) or nowhere (the body), what it's on, and whether it shows. */
async function focusOn(page) {
  const here = await page.evaluate((keeps) => {
    const a = document.activeElement;
    if (!a || a === document.body) return { where: 'nowhere' };
    const where = a.closest('.sidebar') ? 'sidebar' : a.closest('main') ? 'screen' : 'elsewhere';
    const st = getComputedStyle(a);
    const r = a.getBoundingClientRect();
    return {
      where,
      frame: a.tagName === 'IFRAME',
      what: `${a.tagName.toLowerCase()} "${(a.getAttribute('aria-label') || a.textContent || a.value || '').trim().slice(0, 40)}"`,
      sized: r.width > 0 && r.height > 0,
      shows: r.width > 0 && r.height > 0 && (st.outlineStyle !== 'none' || st.boxShadow !== 'none'),
      keeps: a.matches(keeps),
    };
  }, KEEPS_DOWN);
  if (!here.frame) return here;
  // In a frame: the control focused inside it, or the frame holding it
  // itself (nothing in it to take it yet), shown by the frame's own ring.
  let itself = false;
  for (const fr of page.frames()) {
    if (fr === page.mainFrame()) continue;
    const inner = await fr.evaluate((keeps) => {
      if (!document.hasFocus()) return null;
      let a = document.activeElement;
      while (a?.shadowRoot?.activeElement) a = a.shadowRoot.activeElement;
      if (!a || a === document.body) return { itself: getComputedStyle(document.documentElement).outlineStyle !== 'none' };
      const st = getComputedStyle(a);
      return { what: a.tagName.toLowerCase(), shows: st.outlineStyle !== 'none' || st.boxShadow !== 'none', keeps: a.matches(keeps) };
    }, KEEPS_DOWN).catch(() => null);
    if (inner?.what) return { where: 'screen', what: `frame: ${inner.what}`, shows: inner.shows, keeps: inner.keeps };
    if (inner) itself = inner.itself;
  }
  return { ...here, what: 'a frame, itself', shows: here.sized && (here.shows || itself) };
}

/** Presses `key` and returns where focus settles: focus moved into a
 *  frame arrives there by a message, so a moment after. */
async function pressFor(page, key) {
  await page.keyboard.press(key);
  let at = await focusOn(page);
  for (let i = 0; i < 30 && at.frame && at.what === 'a frame, itself'; i++) {
    await page.waitForTimeout(100);
    at = await focusOn(page);
  }
  return at;
}

/** Opens `hash` and walks it by keyboard alone: from its sidebar link,
 *  Right reaches the screen, and Down moves on through it, focus always
 *  on a control that shows it has it. */
async function keyboardOnly(page, name, hash) {
  await page.goto('about:blank');
  await page.goto(`/app.html${hash}`);
  await expect(page.locator(HEADING).first()).toBeVisible();
  // As someone would: once it has drawn.
  await drawn(page, expect);
  // Its link, or the first, where one shows: a collapsed group hides it.
  const link = page.locator(`${SIDEBAR} a[href$="${hash}"]:visible`).first();
  await ((await link.count()) ? link : page.locator(`${SIDEBAR} a:visible`).first()).focus();
  let at = await focusOn(page);
  for (let i = 0; i < 4 && at.where !== 'screen'; i++) {
    at = await pressFor(page, 'ArrowRight');
  }
  soft(at.where, `${name}: Right from the sidebar reaches the screen`).toBe('screen');
  if (at.where !== 'screen') return;
  for (let i = 0; i < KEY_STEPS; i++) {
    soft(at.where, `${name}: focus kept, step ${i}`).not.toBe('nowhere');
    soft(at.shows, `${name}: step ${i}, the focus shows on ${at.what}`).toBe(true);
    if (at.keeps) break;
    at = await pressFor(page, 'ArrowDown');
  }
}

/** The sizes a plugin's settings are gone through at: a laptop's and a phone's. */
const SETTINGS_SIZES = [{ width: 1280, height: 800 }, { width: 390, height: 844 }];

// A help that lists fixed values, at its start or after a colon (`a (one) or
// b`, `a, b, c`), once its examples are out of it.
const VALUE = String.raw`[a-z][\w-]*(?: \([^)]*\))?`;
const LISTS_VALUES = String.raw`(?:^|: )${VALUE}(?:,? or ${VALUE}|(?:, ${VALUE})+,? (?:or|and) ${VALUE}|(?:, ${VALUE}){2,})(?=[.:;]|$)`;

/** Run on a plugin's details: each setting with no word on what it's for,
 *  each field typed in freely whose help lists the values it takes (its
 *  setting's `options`), and each field or button a screen reader has no
 *  name for. */
function unexplained(panel, listsValues) {
  const said = (e) => (e ? e.textContent.trim() : '');
  const helpless = [...panel.querySelectorAll('.plugin-setting')].filter((row) => row.querySelector('.plugin-setting-head') && !said(row.querySelector('.plugin-setting-help')));
  const named = (e) => e.getAttribute('aria-label') || said(e.labels && e.labels[0]) || (e.tagName === 'BUTTON' && (e.title || /\w/.test(e.textContent)));
  const nameless = [...panel.querySelectorAll('input, select, textarea, button')].filter((e) => !named(e));
  const typed = [...panel.querySelectorAll('input[type="text"][aria-describedby], textarea[aria-describedby]')].filter((e) => {
    const help = said(document.getElementById(e.getAttribute('aria-describedby')));
    return new RegExp(listsValues).test(help.replace(/\b(e\.g\.|such as|for example)[^.;)]*/g, ''));
  });
  return [
    ...typed.map((e) => `typed, though its values are fixed: ${named(e)}`),
    ...helpless.map((row) => `no help: ${said(row.querySelector('.plugin-setting-head'))}`),
    ...nameless.map((e) => `no name: ${e.outerHTML.slice(0, 80)}`),
  ];
}

/** Tabs through `panel` from its top: each control Tab doesn't reach, and
 *  each it reaches out of sight or with no ring. */
async function tabThrough(page, panel) {
  const controls = await panel.evaluate((box) => {
    const all = [...box.querySelectorAll('button, a[href], input, select, textarea, summary')].filter((e) => !e.disabled && e.checkVisibility());
    window.__tabbed = { all, reached: new Set(), wrong: [] };
    box.scrollTop = 0;
    all[0].focus();
    return all.length;
  });
  for (let n = 0; n < controls + 5; n++) {
    const more = await page.evaluate(() => {
      const { all, reached, wrong } = window.__tabbed;
      const at = document.activeElement;
      if (!all.includes(at) || reached.has(at)) return reached.size < all.length && !reached.has(at);
      reached.add(at);
      const r = at.getBoundingClientRect();
      const st = getComputedStyle(at);
      const what = `${at.tagName.toLowerCase()} "${(at.getAttribute('aria-label') || at.title || at.textContent).trim().slice(0, 40)}"`;
      if (r.bottom <= 0 || r.top >= innerHeight || r.right <= 0 || r.left >= innerWidth) wrong.push(`${what} has focus out of sight`);
      if (reached.size > 1 && st.outlineStyle === 'none' && st.boxShadow === 'none') wrong.push(`${what} has focus with no ring`);
      return reached.size < all.length;
    });
    if (!more) break;
    await page.keyboard.press('Tab');
  }
  return page.evaluate(() => {
    const { all, reached, wrong } = window.__tabbed;
    delete window.__tabbed;
    return [...wrong, ...all.filter((e) => !reached.has(e)).map((e) => `${e.tagName.toLowerCase()} "${(e.getAttribute('aria-label') || e.title || e.textContent).trim().slice(0, 40)}" isn't reached`)];
  });
}

test.describe('Every screen', () => {
  test.describe('use', () => {
    test('Each view in contributions (listed or not) opens with its heading, every frame started, nothing left loading, no console error, no failed request and no notice; a by-type view once for each type the sidebar lists', async ({ page, errors }) => {
      await walk(page, errors);
    });
    test('#home, #plugins, #users, #doctor and #log open with no console error, no failed request and no notice', async ({ page, errors }) => {
      for (const hash of ['#home', '#plugins', '#users', '#doctor', '#log']) {
        await test.step(hash, () => opensCleanly(page, errors, hash));
      }
    });
    test('Keyboard only: on every screen, Right from the sidebar reaches the screen and Down moves through it, focus always on a control and showing', async ({ page }) => {
      test.setTimeout(15 * 60_000);
      const screens = [...['#home', '#plugins', '#users', '#doctor', '#log'].map((hash) => ({ name: hash, hash })), ...await offered(page)];
      for (const s of screens) await test.step(s.name, () => keyboardOnly(page, s.name, s.hash));
    });
  });

  test.describe("nothing cut off", () => {
    test("On every screen, no button, link or field is cut off by what it's in, at 1920x1080, 1024x768 and 375x812", async ({ page }) => {
      test.setTimeout(15 * 60_000);
      const screens = [...['#home', '#plugins', '#users', '#doctor', '#log'].map((hash) => ({ name: hash, hash })), ...await offered(page)];
      for (const s of screens) {
        await test.step(s.name, async () => {
          await page.goto('about:blank');
          await page.goto(`/app.html${s.hash}`);
          await drawn(page, soft);
          soft(await cutAtSizes(page), s.name).toEqual([]);
        });
      }
    });
  });

  test.describe("every plugin's settings", () => {
    test("Each installed plugin's details open with no console error, writing nothing: every setting says what it's for, every field has a name, Tab reaches each control and shows it, and none is cut off, at 1920, 1280 and 390 wide", async ({ page, errors }) => {
      test.setTimeout(20 * 60_000);
      // The app's own list of them, whichever plugin draws the page.
      await rewrite(page, /\/api\/v1\/contributions$/, (c) => ({ ...c, views: (c.views || []).filter((v) => !v.plugins_page) }));
      const written = [];
      await page.route(/\/api\//, (route) => {
        const r = route.request();
        if (r.method() === 'GET') return route.fallback();
        written.push(`${r.method()} ${new URL(r.url()).pathname}`);
        return route.abort();
      });
      const plugins = await (await page.request.get('/api/v1/plugins')).json();
      await page.goto('/app.html#plugins');
      const names = page.locator('main a.link');
      await expect(names).toHaveCount(plugins.length);
      for (let n = 0; n < plugins.length; n++) {
        const name = await names.nth(n).textContent();
        await test.step(name, async () => {
          const before = errors.list().length;
          await names.nth(n).click();
          const panel = page.locator(INSPECTOR);
          await expect(panel.getByRole('heading', { name, exact: true }).first()).toBeVisible();
          await soft(loadingIn(panel), `${name}: nothing still loading`).toHaveCount(0);
          soft(await panel.evaluate(unexplained, LISTS_VALUES), `${name}: what doesn't say what it is`).toEqual([]);
          for (const size of SETTINGS_SIZES) {
            await page.setViewportSize(size);
            soft(await tabThrough(page, panel), `${name}: by Tab, ${size.width} wide`).toEqual([]);
          }
          soft(await cutAtSizes(page, [SIZES[0], ...SETTINGS_SIZES]), `${name}: cut off`).toEqual([]);
          await panel.getByRole('button', { name: 'Close', exact: true }).click();
          soft(errors.list().slice(before), `${name}: errors`).toEqual([]);
        });
      }
      soft(written, 'written by opening them').toEqual([]);
    });
  });

  test.describe('who sees what', () => {
    test('The user sees each view contributions lists for them open with no console error, no failed request and no notice', async ({ as }) => {
      const page = await as('user');
      await walk(page, watchErrors(page));
    });
  });
});
