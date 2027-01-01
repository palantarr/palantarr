// What a browser test of palantarr, or of a plugin's screens in it, is
// written with: Playwright's `test` and `expect`, signed in as a stack's
// user, with the page's errors watched, and helpers that open a view and
// find a plugin's screen whether it runs in the page or in a frame.
//
//   import { test, expect, openView, screen } from '@palantarr/e2e';
//
//   test('the shelf lists its books', async ({ page, errors }) => {
//     await openView(page, 'shelf-plugin', 'shelf');
//     await expect((await screen(page, 'shelf-books')).getByRole('row')).not.toHaveCount(0);
//     errors.expectNone();
//   });
//
// Run by tests/e2e (its config and container); a plugin's specs live in its
// own folder, `e2e/*.spec.mjs`, and import this package as they depend on the
// SDK. Each screen's selectors are a module beside its spec
// (`<screen>.selectors.mjs`).
import path from 'node:path';

import { test as base, expect } from '@playwright/test';

export { expect };
export * from './session.mjs';

/** The stack's sign-ins (its Dex's static users, the local stacks' own). */
export const USERS = {
  admin: { email: process.env.E2E_ADMIN_EMAIL || 'admin@example.com', password: process.env.E2E_ADMIN_PASSWORD || 'password' },
  user: { email: process.env.E2E_USER_EMAIL || 'user@example.com', password: process.env.E2E_USER_PASSWORD || 'password' },
};

/** Where a user's signed-in browser state is kept between the sign-in and the specs. */
export function signedIn(who) {
  return path.join(process.env.E2E_AUTH_DIR || 'results/.auth', `${who}.json`);
}

/** Signs `page` in as `who` through the stack's login, as a person does. */
export async function signIn(page, who) {
  const { email, password } = USERS[who];
  await page.goto('/app.html#home');
  await page.locator('input[name="login"]').fill(email);
  await page.locator('input[name="password"]').fill(password);
  await page.locator('button[type="submit"]').click();
  await page.waitForURL(/\/app\.html/);
  await expect(page.locator('.sidebar')).toBeVisible();
}

/** What went wrong on `page` that a person wouldn't see in the screen
 *  itself: console errors, uncaught exceptions, failed requests and API
 *  answers of 400 or more. `expectNone()` fails the test on any. */
export function watchErrors(page) {
  const seen = [];
  page.on('console', (m) => { if (m.type() === 'error') seen.push(`console: ${m.text()}`); });
  page.on('pageerror', (e) => seen.push(`uncaught: ${e.message}`));
  page.on('requestfailed', (r) => {
    const err = r.failure()?.errorText;
    // Navigation and reloads abort open SSE streams and in-flight background polls.
    if (err === 'net::ERR_ABORTED') return;
    seen.push(`failed: ${r.method()} ${r.url()} (${err})`);
  });
  page.on('response', (r) => {
    if (r.status() >= 400 && new URL(r.url()).pathname.startsWith('/api/')) seen.push(`HTTP ${r.status()}: ${r.request().method()} ${r.url()}`);
  });
  return {
    list: () => [...seen],
    expectNone: () => expect(seen, 'errors on the page').toEqual([]),
  };
}

/** Skips the test unless `plugin` is live on the stack: a stack runs the
 *  plugins it was deployed with, not necessarily every one with specs. */
export async function needsPlugin(page, plugin) {
  const res = await page.request.get('/api/v1/plugins');
  const live = res.ok() && (await res.json()).some((p) => p.id === plugin);
  base.skip(!live, `${plugin} isn't running on this stack`);
}

/** Offers `plugin`'s view `id` (its `ui`: `{ module, element }`) on
 *  `page` where its plugin runs but isn't set up on this stack, which
 *  leaves the view out: for a screen over `fakeApp`'s answers. */
export async function offerView(page, plugin, id, ui) {
  await page.route(/\/api\/v1\/contributions$/, async (route) => {
    const response = await route.fetch();
    const c = await response.json();
    const views = c.views.filter((v) => v.plugin !== plugin || v.id !== id);
    await route.fulfill({ response, json: { ...c, views: [...views, { plugin, id, label: id, section: 'main', order: 0, ui }] } });
  });
}

/** Runs `plugins`' screens in the page on `page`, as a trusted plugin's
 *  are: a framed screen has no place for what others add to it. */
export async function runInApp(page, ...plugins) {
  await page.route(/\/api\/v1\/contributions$/, async (route) => {
    const response = await route.fetch();
    const c = await response.json();
    await route.fulfill({ response, json: { ...c, in_app: [...new Set([...(c.in_app || []), ...plugins])] } });
  });
}

/** Stands in for `plugin`'s own backend on `page`: `answers` by path, each
 *  the JSON or what gives it from the body and query sent; `refused` for
 *  one it refuses. A read with no answer here goes to the plugin; a write
 *  never does, so nothing a test presses is kept. Answers what was written,
 *  in order, each `[path, body]`. */
export async function fakeApp(page, plugin, answers) {
  const written = [];
  await page.route(new RegExp(`/api/v1/plugins/${plugin}/app/`), async (route) => {
    const request = route.request();
    const url = new URL(request.url());
    const path = url.pathname.split('/app/')[1];
    const read = request.method() === 'GET';
    if (read && !(path in answers)) return route.fallback();
    const body = read ? null : request.postDataJSON();
    if (!read) written.push([path, body]);
    const answer = answers[path] ?? {};
    const said = typeof answer === 'function' ? await answer(body, url.searchParams) : answer;
    return route.fulfill(said instanceof Refused ? { status: said.status, json: { error: said.why } } : { json: said });
  });
  return written;
}

class Refused {
  constructor(status, why) { Object.assign(this, { status, why }); }
}

/** An answer of `fakeApp`'s that refuses, saying `why`. */
export const refused = (why, status = 400) => new Refused(status, why);

/** Answers the app's own dialog (a screen's confirm or prompt): `text`
 *  typed first, when given; `false` cancels. */
export async function answerDialog(page, text) {
  const dialog = page.getByRole('dialog');
  await expect(dialog).toBeVisible();
  if (typeof text === 'string') await dialog.getByRole('textbox').fill(text);
  await dialog.getByRole('button', { name: text === false ? 'Cancel' : 'OK', exact: true }).click();
  await expect(dialog).toHaveCount(0);
}

/** Opens `plugin`'s view `id` (with `params`, e.g. `{ type: 'book' }`). */
export async function openView(page, plugin, id, params = {}) {
  const q = new URLSearchParams({ plugin, id, ...params });
  await page.goto(`/app.html#view?${q}`);
  await expect(page.locator('main h1, main h2').first()).toBeVisible();
}

/** Opens `item` (a library or search row: plugin, media_type, id, title)
 *  in its panel, by the app's search answering with it alone: wherever it
 *  lives, whichever plugin lists it. The panel's locator. */
export async function openItem(page, item) {
  await page.route(/\/api\/v1\/search(\?|$)/, (route) => route.fulfill({ json: { results: [item], failures: [] } }));
  await page.goto('/app.html#home');
  await page.locator('#search-btn').click();
  await page.locator('#palette input').fill(item.title);
  // A result's row, not "View all results for …", which names the title
  // too and is there before the search answers.
  await page.locator('#palette .palette-item:not(.palette-all)').filter({ hasText: item.title }).first().click();
  const panel = page.locator('#inspector');
  await expect(panel).toBeVisible();
  return panel;
}

/** The library's row that has a file named as `file` (a pattern), if one
 *  has. */
export async function titleWithFile(page, file) {
  const res = await page.request.get('/api/v1/library/page?limit=500');
  const { rows } = await res.json();
  return rows.find((r) => (r.files || []).some((f) => file.test(f.name)));
}

/** Opens `item` with its viewer by the viewer's verb (`Play`, `Read`,
 *  `Launch`): the overlay, and the viewer's frame in it. */
export async function openViewer(page, item, verb) {
  const panel = await openItem(page, item);
  await panel.getByRole('button', { name: verb, exact: true }).click();
  const overlay = page.locator('.viewer-overlay');
  await expect(overlay).toBeVisible();
  return { overlay, frame: overlay.frameLocator('iframe') };
}

/** Waits until what the viewer in `frame` opened runs. A viewer says so
 *  itself, by `data-running` on its screen, once the program it hands its
 *  content to has taken it: a picture alone may be that program's own menu,
 *  over content it refused. */
export const running = (frame, timeout = 25_000) => expect(frame.locator('[data-running]')).toBeAttached({ timeout });

/** Closes `overlay`, whose viewer opened a session (`sessions`, the path
 *  its viewer's are started at): the session is ended with it. */
export async function closeSession(page, overlay, sessions) {
  const ended = page.waitForResponse((r) => r.url().includes(sessions) && r.request().method() === 'DELETE');
  await overlay.getByRole('button', { name: 'Close viewer' }).click();
  expect((await ended).status()).toBe(204);
  await expect(overlay).toBeHidden();
}

/** Starts sessions of `item` (a library row) at `sessions` until its
 *  plugin says as many run as may, does `act`, and ends them. */
export async function withSessionsFull(page, sessions, item, act) {
  await page.goto('/app.html#home');
  const { plugin, media_type, id: item_id } = item;
  const ids = [];
  try {
    for (;;) {
      const r = await page.request.post(sessions, { data: { item: { plugin, media_type, item_id } } });
      expect(r.status()).toBe(200);
      const got = await r.json();
      if (got.state !== 'started') break;
      ids.push(got.id);
      expect(ids.length).toBeLessThan(20);
    }
    await act();
  } finally {
    for (const id of ids) await page.request.delete(`${sessions}/${id}`);
  }
}

/** Opens Your settings (the user's own, with plugins' settings sections),
 *  from the sidebar. */
export async function openYourSettings(page) {
  await page.goto('/app.html#home');
  await page.locator('.sidebar button.user-name').click();
}

/** A plugin's screen, its element `element`: in the page for a trusted
 *  plugin, else inside its sandboxed frame. A locator for the element
 *  either way, once it's there. */
export async function screen(page, element) {
  let found;
  await expect.poll(async () => {
    for (const frame of page.frames()) {
      if (await frame.locator(element).count().catch(() => 0)) { found = frame.locator(element); return true; }
    }
    return false;
  }, { message: `${element} on the page or in a plugin's frame` }).toBe(true);
  return found;
}

/** What a screen shows until it has drawn. */
const LOADING = /^\s*Loading\b.*(…|\.\.\.)\s*$/;

/** What in `scope` (a page, a frame, a part of one) says it's loading, to
 *  whoever looks: a line put away is still in the page, and doesn't count. */
export const loadingIn = (scope) => scope.getByText(LOADING).filter({ visible: true });

/** Waits until no loading placeholder remains in `scope` and images/fonts on
 *  `page` have finished drawing. */
export async function settled(page, scope = page) {
  await expect(loadingIn(scope)).toHaveCount(0);
  await page.evaluate(async () => {
    await document.fonts.ready;
    await Promise.all(
      Array.from(document.images)
        .filter((img) => !img.complete && img.loading !== 'lazy')
        .map((img) => new Promise((done) => {
          img.addEventListener('load', done, { once: true });
          img.addEventListener('error', done, { once: true });
        })),
    );
  });
}

/** Playwright's `test`, with a page signed in as the admin (`page`), a page
 *  for any other user (`as('user')`), and `errors` watched on `page`. A
 *  page's routes end with its test: answers still on their way when it ends
 *  are dropped, not failed. */
export const test = base.extend({
  storageState: async ({}, use) => use(signedIn('admin')),
  page: async ({ page }, use) => {
    await use(page);
    await page.unrouteAll({ behavior: 'ignoreErrors' });
  },
  errors: async ({ page }, use) => use(watchErrors(page)),
  as: async ({ browser }, use) => {
    const contexts = [];
    await use(async (who) => {
      const context = await browser.newContext({ storageState: signedIn(who) });
      contexts.push(context);
      return context.newPage();
    });
    await Promise.all(contexts.map((c) => c.close()));
  },
});
