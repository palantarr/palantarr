// What the admin and someone who isn't one do in a scenario behind the
// login, by the words on the screens: the stack set up, titles asked for and
// watched; and what the app says there is.
import { test as base } from '@playwright/test';
import { expect, openView, screen, signIn } from '@palantarr/e2e';

import { openLibrary, openTitle } from '../android/steps.mjs';
import { answer, inUse as usedHere, labelled, pluginPanel, saveSettings } from './steps.mjs';

export { answer, expect };

/** Whoever runs the stack, and someone who isn't an admin, each signed in,
 *  in a browser of their own: `admin`, `viewer`. */
export const test = base.extend({
  admin: async ({ browser }, use) => person(browser, 'admin', use),
  viewer: async ({ browser }, use) => person(browser, 'user', use),
});

async function person(browser, who, use) {
  const context = await browser.newContext({ baseURL: base.info().project.use.baseURL });
  const page = await context.newPage();
  await signIn(page, who);
  await use(page);
  await context.close();
}

// --- Set up ---

/** Its Plugins page is the plugin store's. */
const STORE = { inStore: true };

/** Waits until the plugin called `name` goes by what's set for `label`. */
export const inUse = (admin, name, label) => usedHere(admin, name, label, STORE);

/** Approves everything the plugin called `name` asks for, from its panel. */
export async function approveAll(admin, name) {
  const panel = await pluginPanel(admin, name, STORE);
  const permissions = panel.locator('[id^="permissions-"]');
  await expect(permissions).not.toContainText('Loading…');
  const waiting = permissions.locator('.row', { hasText: 'Not approved' });
  for (let left = await waiting.count(); left > 0; left -= 1) {
    await waiting.first().getByRole('button', { name: 'Approve' }).click();
    await expect(waiting).toHaveCount(left - 1);
  }
}

/** Gives `input` its `value`: typed; picked by its label where it's one of a
 *  few; or, where it's several of them, an array of the labels ticked. */
async function give(input, value) {
  if (Array.isArray(value)) {
    await input.getByRole('checkbox').first().waitFor();
    for (const box of await input.getByRole('checkbox').all()) await box.uncheck();
    for (const label of value) await input.getByRole('checkbox', { name: label, exact: true }).check();
  } else if (await input.evaluate((e) => e.tagName === 'SELECT')) {
    await input.selectOption({ label: value });
  } else {
    await input.fill(value);
  }
}

/** Sets the plugin called `name`: each field by its label. */
export async function configure(admin, name, fields) {
  const panel = await pluginPanel(admin, name, STORE);
  for (const [label, value] of Object.entries(fields)) await give(panel.getByLabel(label, { exact: true }), value);
  await saveSettings(admin, panel);
}

/** Adds `entries` to the list called `label` of the plugin called `name`. */
export async function addEntries(admin, name, label, entries) {
  const panel = await pluginPanel(admin, name, STORE);
  const list = panel.locator('.plugin-setting').filter({ has: admin.locator('.plugin-setting-head', { hasText: label }) });
  for (const [n, fields] of entries.entries()) {
    await list.getByRole('button', { name: '+ Add entry' }).click();
    const entry = list.locator('.plugin-list-entry').nth(n);
    for (const [field, value] of Object.entries(fields)) {
      const input = entry.locator('.plugin-list-field').filter({ has: labelled(admin, field) }).locator('.field-input');
      await give(input, value);
    }
  }
  await saveSettings(admin, panel);
}

/** Runs every plugin's jobs. */
export async function runEveryJob(admin) {
  const { jobs } = await answer(admin, 'jobs');
  for (const { plugin, id } of jobs) {
    const ran = await admin.request.post(`/api/v1/jobs/${plugin}/${id}/run`, { data: {} });
    expect(ran.status(), `${plugin}'s ${id}`).toBe(200);
  }
}

// --- Asking ---

/** Searches Request media for `title`, of the type called `type`: the view. */
export async function searchToAsk(viewer, type, title) {
  await openView(viewer, 'palantarr-requests', 'request');
  const view = await screen(viewer, 'palantarr-request-search');
  await view.getByLabel('Media type').selectOption({ label: type });
  await view.getByLabel('Search', { exact: true }).fill(title);
  await view.getByRole('button', { name: 'Search', exact: true }).click();
  return view;
}

/** Asks for `title` of `year`, of the type called `type`, on Request media. */
export async function request(viewer, type, { title, year }) {
  const view = await searchToAsk(viewer, type, title);
  // The catalogue's own result beside it can't be asked for.
  const rows = view.locator('.rq-row', { hasText: title }).filter({ hasText: String(year) });
  await rows.getByRole('button', { name: 'Request', exact: true }).click();
  await expect(rows.filter({ hasText: 'Waiting for approval' })).toHaveCount(1);
}

/** The Requests view, opened anew: the page reads where each stands when
 *  it's opened. */
export async function openRequests(page) {
  await page.goto('/app.html#home');
  await openView(page, 'palantarr-requests', 'requests');
  return screen(page, 'palantarr-requests');
}

/** Clicks Approve on `title`, in the list of what's waiting: the view. */
export async function clickApprove(admin, { title }) {
  const view = await openRequests(admin);
  await view.locator('.row', { hasText: title }).getByRole('button', { name: 'Approve', exact: true }).click();
  return view;
}

/** Approves `title`, from the list of what's waiting. */
export async function approve(admin, title) {
  const view = await clickApprove(admin, title);
  await expect(view.getByText('Waiting for approval')).toHaveCount(0);
}

/** `title`'s status on the viewer's own Requests. */
export async function statusShown(viewer, { title }) {
  const view = await openRequests(viewer);
  return view.locator('.row', { hasText: title }).locator('.tag').last().innerText();
}

/** Someone asks for `title`, and an admin approves. */
export async function askedFor(viewer, admin, type, title) {
  await request(viewer, type, title);
  await approve(admin, title);
}

// --- Listing ---

/** The library's films and series, once it names `plugin` as the one not
 *  answering: a library the server read in the last half minute is listed as
 *  it was. */
export async function listedWithout(viewer, plugin) {
  let page;
  await expect.poll(async () => {
    page = await answer(viewer, 'library/page?media_types=movie,series&limit=100');
    return [...new Set(page.failures.map((f) => f.plugin))];
  }, { message: `${plugin}, named as not answering`, timeout: 90_000 }).toEqual([plugin]);
  return page.rows;
}

// --- Watching ---

/** How far from where it was left it may go on: the seconds it plays
 *  between being put there and closed, and being opened and looked at. */
const NEAR = 10;

/** Plays `title`, of `type`, from the library: it goes on from second
 *  `from`, plays, and is closed at `to`. */
export async function watch(viewer, type, { title }, { from, to }) {
  const panel = await openTitle(viewer, await openLibrary(viewer, type), title);
  await panel.getByRole('button', { name: 'Play', exact: true }).click();
  const video = (await screen(viewer, 'palantarr-player')).locator('video');
  const at = () => video.evaluate((v) => v.currentTime);
  await expect.poll(at, { message: `${title}, playing` }).toBeGreaterThan(from + 0.5);
  const began = await at();
  expect(began, `${title}, from where it was left`).toBeLessThan(from + NEAR);
  await expect.poll(at, { message: `${title}, playing on` }).toBeGreaterThan(began + 1);
  expect(await video.evaluate((v) => [v.paused, v.videoWidth > 0]), 'its picture, moving').toEqual([false, true]);
  await video.evaluate((v, second) => { v.currentTime = second; }, to);
  await expect.poll(at, { message: `${title}, playing from ${to}` }).toBeGreaterThan(to + 1);
  const kept = viewer.waitForResponse((r) => r.request().method() !== 'GET' && r.url().includes('/api/v1/progress/'));
  await video.evaluate((v) => v.pause());
  expect((await kept).ok(), 'its position, kept').toBe(true);
  await viewer.getByRole('button', { name: 'Close viewer' }).click();
  await expect(viewer.locator('.viewer-overlay')).toBeHidden();
}

// --- What there is ---

/** What the app says there is, to `viewer`: the films and series in the
 *  library, who didn't say, and how each request stands. */
export async function said(viewer) {
  const [library, mine] = await Promise.all([
    answer(viewer, 'library/page?media_types=movie,series&limit=100'), answer(viewer, 'plugins/palantarr-requests/app/mine'),
  ]);
  return {
    failures: library.failures.map((f) => `${f.plugin}: ${f.error}`),
    titles: library.rows.map((r) => `${r.title}: ${r.available ? 'available' : 'not available'}`).sort(),
    requests: Object.fromEntries(mine.requests.map((r) => [r.title, r.status])),
  };
}
