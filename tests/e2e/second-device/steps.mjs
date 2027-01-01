// What a person does on either side of the scenario, by the words on the
// screens, and what both sides have once they've settled.
import { randomBytes } from 'node:crypto';
import { readFile, writeFile } from 'node:fs/promises';

import { test as base } from '@playwright/test';
import { expect, openView, running, screen } from '@palantarr/e2e';

import { openLibrary, openTitle } from '../android/steps.mjs';
import { answer, inUse, pluginPanel, runJob, saveSettings } from '../scenario/steps.mjs';
import { SIDEBAR } from '../specs/shell.selectors.mjs';
import { DEVICE, GAMES, LIBRARY, RESULTS, SAVES, SERVER, files, save, sha256 } from './sides.mjs';

export { answer, expect, inUse, pluginPanel, saveSettings };

const EMULATOR = 'emulatorjs-integration';
/** What a save's second copy is called here: its game's title and this. */
export const COPY = ' (copy)';
/** A pass (every 30 s), a job each side of it (20 s) and a file left to
 *  settle, with room: a machine busy with other work. */
const SETTLES = 150_000;

/** Both sides' pages, open, each in a browser of its own: `server`, `device`. */
export const test = base.extend({
  server: async ({ browser }, use) => side(browser, SERVER, use),
  device: async ({ browser }, use) => side(browser, DEVICE, use),
});

async function side(browser, baseURL, use) {
  const context = await browser.newContext({ baseURL });
  const page = await context.newPage();
  await page.goto('/app.html#home');
  await expect(page.locator(SIDEBAR)).toBeVisible();
  await use(page);
  await context.close();
}

// --- Set up ---

/** Presses the device's Sync now, on Device folders' page: its screen. */
export async function syncNow(device) {
  await openView(device, 'device-sync', 'folders');
  const folders = await screen(device, 'palantarr-device-sync');
  await folders.getByRole('button', { name: 'Sync now' }).click();
  return folders;
}

/** Has the server scan the games in its library's folder, from its page,
 *  and approves the emulator's cores, which play them. */
export async function scan(server) {
  await runJob(server, 'Scan game library');
  const approved = await server.request.put(`/api/v1/broker/grants/${EMULATOR}/fetches.cores`, { data: { approved: true } });
  expect(approved.status(), await approved.text()).toBeLessThan(300);
}

// --- Playing ---

/** Plays `title` from the library until its core runs, and pauses it, so
 *  its save is what's put there; `during` it; then closes it, which keeps
 *  its save. */
export async function play(page, title, during = async () => {}) {
  const panel = await openTitle(page, await openLibrary(page, 'game'), title);
  await panel.getByRole('button', { name: 'Launch', exact: true }).click();
  const overlay = page.locator('.viewer-overlay');
  const frame = overlay.frameLocator('iframe');
  // Closed before its core runs it, there's no save yet.
  await running(frame, 60_000);
  await inMenu(overlay, frame, 'Pause');
  await during(overlay, frame);
  await overlay.getByRole('button', { name: 'Close viewer' }).click();
  await expect(overlay).toBeHidden();
}

/** Presses `name` in the emulator's menu, which shows under the pointer. */
async function inMenu(overlay, frame, name) {
  await overlay.locator('iframe').hover();
  await frame.getByRole('button', { name, exact: true }).click();
}

/** The copy of `title`'s save kept beside it kept over it, from the list of
 *  saves in the emulator. */
export async function keepTheCopy(page, title) {
  await play(page, title, async (overlay, frame) => {
    await frame.getByRole('button', { name: 'Saves: kept twice, choose one' }).click();
    await frame.locator('li', { hasText: `${title}: in-game save, a second copy` }).getByRole('button', { name: 'Keep', exact: true }).click();
    await page.locator('.settings-modal').getByRole('button', { name: 'OK', exact: true }).click();
    await expect(frame.getByRole('button', { name: 'Saves', exact: true })).toBeVisible();
  });
}

/** How big each game's battery save is, by its cartridge. */
const SAVE_BYTES = { ucity: 128 << 10, shocklobster: 8 << 10, 'shock-lobster-3': 8 << 10 };

/** Plays `title`, giving it a new save by the emulator's menu, as if played
 *  that far. The digest. */
export async function saveInBrowser(page, title) {
  const bytes = randomBytes(SAVE_BYTES[title]);
  await play(page, title, async (overlay, frame) => {
    const [chooser] = await Promise.all([page.waitForEvent('filechooser'), inMenu(overlay, frame, 'Import Save File')]);
    await chooser.setFiles({ name: 'a.srm', mimeType: 'application/octet-stream', buffer: bytes });
  });
  await expect.poll(async () => (await saves(page))[title], { message: `${title}'s save, kept` }).toBe(sha256(bytes));
  return sha256(bytes);
}

/** The in-game saves this side keeps, by their game's title: the digest of
 *  each; a second copy's under `<title> (copy)`. */
export async function saves(page) {
  const { items } = await answer(page, `plugins/${EMULATOR}/app/sram`);
  const each = items.map(async (s) => {
    const { data } = await answer(page, `plugins/${EMULATOR}/app/sram/${encodeURIComponent(s.key)}`);
    return [`${s.title}${s.conflict ? COPY : ''}`, sha256(Buffer.from(data, 'base64'))];
  });
  return Object.fromEntries(await Promise.all(each));
}

// --- Both sides ---

const EXPECTED = `${RESULTS}/expected.json`;

/** What both sides are to have, by digest, kept from one step to the next:
 *  `games` by path, and `saves` by their game's title. */
export const expected = async () => JSON.parse(await readFile(EXPECTED, 'utf8'));
export const nowExpected = (all) => writeFile(EXPECTED, `${JSON.stringify(all, null, 2)}\n`);

/** What both sides have. The device's save files are called after their
 *  games' files, which here are called as the games are. */
export async function both(server, device) {
  const titles = async (page) => (await answer(page, 'library/page?media_types=game&limit=50')).rows.map((r) => r.title).sort();
  const [onServer, onDevice] = [{}, {}];
  [onServer.titles, onServer.games, onServer.saves] = await Promise.all([titles(server), files(LIBRARY.here), saves(server)]);
  [onDevice.titles, onDevice.games, onDevice.saves, onDevice.saveFiles] = await Promise.all([titles(device), files(GAMES.here), saves(device), files(SAVES.here)]);
  const { pending, error } = await answer(device, 'sync/status');
  return { onServer, onDevice, pending, error };
}

/** The same, as `expected` has it. With a save kept twice, the device's
 *  file is the program's there, the copy, until one is chosen. */
export function asExpected({ games, saves: kept }) {
  const titles = Object.keys(games).map((p) => p.split('/').pop().replace(/\.\w+$/, '')).sort();
  const ofGames = Object.entries(kept).filter(([t]) => !t.endsWith(COPY));
  const saveFiles = Object.fromEntries(ofGames.map(([t, digest]) => [`${t}.srm`, kept[t + COPY] || digest]));
  return { onServer: { titles, games, saves: kept }, onDevice: { titles, games, saves: kept, saveFiles }, pending: 0, error: null };
}

/** When the device's pass and its jobs that move files last ran through. */
async function lastRuns(device) {
  const [{ last_synced: pass }, { jobs }] = await Promise.all([answer(device, 'sync/status'), answer(device, 'jobs')]);
  const files = jobs.filter((j) => [EMULATOR, 'device-sync'].includes(j.plugin));
  expect(files).toHaveLength(2);
  return [pass, ...files.map((j) => j.last_run && j.last_run.started_at)].map((at) => Date.parse(at || 0));
}

/** Waits until both sides have what's expected, every file by its digest,
 *  and have it still once everything that moves one has run again. */
export async function settled(server, device) {
  const all = asExpected(await expected());
  await expect.poll(() => both(server, device), { message: 'both sides, settled', timeout: SETTLES, intervals: [1000] }).toEqual(all);
  for (let round = 0; round < 2; round += 1) {
    const since = Date.now();
    await expect.poll(async () => Math.min(...await lastRuns(device)), { message: 'a pass and the jobs, again', timeout: SETTLES, intervals: [1000] }).toBeGreaterThan(since);
  }
  expect(await both(server, device), 'both sides, a while later').toEqual(all);
}

/** Writes a new save for `title` in the device's folder, as another program
 *  there does. The digest. */
export const saveOnDevice = (title) => save(`${SAVES.here}/${title}.srm`, randomBytes(SAVE_BYTES[title]));

/** A change on each side goes to the other: the game `inBrowser` saved in
 *  the server's page, and `byProgram` in the device's folder. */
export async function goesBothWays(server, device, { inBrowser, byProgram }) {
  const all = await expected();
  all.saves[inBrowser] = await saveInBrowser(server, inBrowser);
  all.saves[byProgram] = await saveOnDevice(byProgram);
  await nowExpected(all);
  await settled(server, device);
}
