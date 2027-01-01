// What the family does, by the words on the screens, and what there is once
// it's settled. What the admin and whoever asks do beside reading is the
// scenarios' own (scenario/people.mjs).
import { devices } from '@playwright/test';
import { screen, signIn } from '@palantarr/e2e';

import { closeReader, openLibrary, openTitle } from '../android/steps.mjs';
import { expectedIn } from '../scenario/expected.mjs';
import { files, names } from '../scenario/files.mjs';
import { answer, expect, runEveryJob, test as people } from '../scenario/people.mjs';
import { downloadsOf } from '../scenario/source.mjs';
import { TOAST } from '../specs/shell.selectors.mjs';
import * as bookserver from './bookserver.mjs';
import { DEVICE, DOWNLOADS, LIBRARY, RESULTS, SERVED } from './places.mjs';
import { BOOKS, COMICS, FOR_ADULTS } from './titles.mjs';

export * from '../scenario/people.mjs';

/** The longest it takes, with room: a release left alone five minutes
 *  because its source was away, and the job that searches again (every
 *  five). */
export const SETTLES = 900_000;

/** The phone: its size, its touch, its browser's name. */
const { defaultBrowserType: _, ...PHONE } = devices['Pixel 7'];

/** Beside `admin`, on their desktop: whoever isn't one, on a phone, at the
 *  server's page (`phone`), and at their device's own (`device`). */
export const test = people.extend({
  phone: async ({ browser, baseURL }, use) => held(browser, baseURL, use, (page) => signIn(page, 'user')),
  device: async ({ browser }, use) => held(browser, DEVICE, use, (page) => page.goto('/app.html#home')),
});

async function held(browser, baseURL, use, enter) {
  const context = await browser.newContext({ ...PHONE, baseURL });
  const page = await context.newPage();
  await enter(page);
  await use(page);
  await context.close();
}

// --- Reading ---

/** The media type each is listed as. */
export const typeOf = (title) => (Object.values(BOOKS).includes(title) ? 'book' : 'comic');

/** Opens `title` in the reader, from the library: the reader. */
export async function open(page, title) {
  const type = typeOf(title);
  // On a phone the last one's panel covers the library.
  await page.goto('/app.html#home');
  const panel = await openTitle(page, await openLibrary(page, type), title.title);
  await panel.getByRole('button', { name: 'Read', exact: true }).click();
  const reader = await screen(page, 'palantarr-reader');
  await place(reader);
  return reader;
}

/** What the reader says of its place: `Ch 2/5 · Page 1/9`, `Page 3 / 12`. */
const said = async (reader) => (await reader.innerText()).match(/^(Ch \d+\/\d+ · .+|Page \d+(–\d+)? \/ \d+)$/m)?.[0];

/** The reader's place, once it stays: a comic opens at one page, and then at
 *  two if there's room for them. */
export async function place(reader) {
  let before;
  await expect.poll(async () => {
    const at = await said(reader);
    const stays = !!at && at === before;
    before = at;
    return stays;
  }, { message: 'its place, said', intervals: [300] }).toBe(true);
  return before;
}

/** Goes to the next page, until its place is kept: the place. */
export async function turn(page, reader) {
  const before = await place(reader);
  const kept = page.waitForResponse((r) => r.request().method() === 'PUT' && r.url().includes('/api/v1/progress/'));
  await reader.getByRole('button', { name: 'Next →' }).tap();
  expect((await kept).ok(), 'the place, kept').toBe(true);
  await expect.poll(async () => { const at = await said(reader); return !!at && at !== before; }, { message: `on from ${before}` }).toBe(true);
  return place(reader);
}

/** Reads `title` on by `pages`, and closes it: from where, and to where. */
export async function read(page, title, pages) {
  const reader = await open(page, title);
  const from = await place(reader);
  let to = from;
  for (let n = 0; n < pages; n += 1) to = await turn(page, reader);
  await closeReader(page);
  return { from, to };
}

/** The words on the reader's page, of a book. */
export const wordsShown = (reader) => reader.locator('.reader-epub-viewport').evaluate(async (shown) => {
  await Promise.all(shown.getAnimations({ subtree: true }).map((a) => a.finished));
  const { left, right } = shown.getBoundingClientRect();
  const text = document.createTreeWalker(shown, NodeFilter.SHOW_TEXT);
  const range = document.createRange();
  const words = [];
  while (text.nextNode()) {
    for (const found of text.currentNode.data.matchAll(/\S+/g)) {
      range.setStart(text.currentNode, found.index);
      range.setEnd(text.currentNode, found.index + found[0].length);
      const at = range.getClientRects()[0];
      if (at && at.width && at.left >= left && at.left < right) words.push(found[0]);
    }
  }
  return words.join(' ');
});

/** The first few of them. */
export const firstWords = async (reader) => (await wordsShown(reader)).split(' ').slice(0, 6).join(' ');

/** `page`, turned on its side, or back. */
export async function rotate(page) {
  const { width, height } = page.viewportSize();
  await page.setViewportSize({ width: height, height: width });
}

/** The toast, once it says `words`. */
export const told = (page, words) => expect(page.locator(TOAST)).toContainText(words);

// --- What there is ---

/** What there's to be: `comics` in the library (by their names in
 *  titles.mjs; the books always), those `asked` for, the files' `digests`,
 *  and each person's `places` by title. */
export const { expected, nowExpected } = expectedIn(RESULTS);

/** `change` made to what's expected. */
export async function expecting(change) {
  const all = await expected();
  await nowExpected({ ...all, ...change(all) });
}

/** `who` is at `at` in `title` from now on. */
export const nowAt = (who, title, at) => expecting(({ places }) => ({ places: { ...places, [who]: { ...places[who], [title.title]: at } } }));

/** `name`'s comic is to be here from now on, asked for. */
export const nowComing = (name) => expecting(({ comics, asked = [] }) => ({ comics: [...comics, name], asked: [...asked, name] }));

/** What's fetched from the source, and `endedSince`. */
const { fetched, caught, endedSince } = downloadsOf({ downloads: DOWNLOADS, served: SERVED }, { expected, nowExpected });
export { endedSince };

/** Waits until `name`'s comic is being fetched, and expects it from now on. */
export async function caughtUnderWay(name) {
  await caught(name, [COMICS[name].offered]);
  await nowComing(name);
}

/** The library, as `page`'s user has it: its rows, and who didn't say. */
export const library = async (page) => {
  const { rows, failures } = await answer(page, 'library/page?media_types=book,comic,manga&limit=100');
  return { rows, failures: failures.map((f) => `${f.plugin}: ${f.error}`) };
};

/** What the library says of itself: each title, and whether it's here. */
async function listed(page) {
  const { rows, failures } = await library(page);
  return { failures, titles: rows.map((r) => `${r.title}: ${r.available ? 'available' : 'not available'}`).sort() };
}

/** What there is: the library's files by digest, what's left in the
 *  downloads' folder, what the source gave, what the book server has, the
 *  library as each has it, and how each request stands for who asked. */
async function now(admin, phone) {
  const [held, left, gave, server, theirs, mine, { requests }] = await Promise.all([
    files(LIBRARY), names(DOWNLOADS), fetched(), bookserver.has().catch((e) => String(e)),
    listed(admin), listed(phone), answer(phone, 'plugins/palantarr-requests/app/mine'),
  ]);
  // What came is given its series' cover beside it.
  const cover = ([file]) => file.endsWith('/cover.jpg');
  const [covers, titles] = [true, false].map((is) => Object.entries(held).filter((f) => cover(f) === is));
  return { files: Object.fromEntries(titles), covers: covers.map(([file]) => file).sort(), left, fetched: gave, server, admin: theirs, user: mine, requests: Object.fromEntries(requests.map((r) => [r.title, r.status])) };
}

/** The same, as it's expected. */
function asExpected({ comics, asked = [], digests }) {
  const books = Object.values(BOOKS);
  const all = [...comics.map((name) => COMICS[name]), ...books];
  const titles = (some) => ({ failures: [], titles: some.map((t) => `${t.title}: available`).sort() });
  return {
    files: Object.fromEntries(all.map((t) => [t.filed, digests[t.filed]])),
    covers: asked.map((name) => `comics/${COMICS[name].series}/cover.jpg`).sort(),
    left: [],
    fetched: Object.fromEntries(asked.map((name) => [COMICS[name].offered, 1])),
    server: books.map((b) => b.title).sort(),
    admin: titles(all),
    user: titles(all.filter((t) => !FOR_ADULTS.includes(t))),
    requests: Object.fromEntries(asked.map((name) => [COMICS[name].title, 'available'])),
  };
}

/** Waits until the device says it's in step with the server, nothing waiting. */
export async function inStep(device) {
  await expect.poll(async () => {
    const { error, pending, last_synced: last, refused_places: refused = [] } = await answer(device, 'sync/status');
    return { error, pending, refused, synced: !!last };
  }, { message: 'in step', timeout: 90_000 }).toEqual({ error: null, pending: 0, refused: [], synced: true });
}

/** Each of `places` is where its reader left it: `pages` are theirs, by who. */
export async function inTheirPlaces(pages) {
  const { places } = await expected();
  for (const [who, page] of Object.entries(pages)) {
    for (const [title, at] of Object.entries(places[who] || {})) {
      const of = [...Object.values(COMICS), ...Object.values(BOOKS)].find((t) => t.title === title);
      const reader = await open(page, of);
      expect(await place(reader), `${title}, where the ${who} left it`).toBe(at);
      await closeReader(page);
    }
  }
}

/** Waits until there's what's expected, no more and no less; each is in
 *  their place; and it's so still once every plugin's jobs have run again. */
export async function settled(admin, phone) {
  const want = asExpected(await expected());
  await expect.poll(() => now(admin, phone), { message: 'settled', timeout: SETTLES, intervals: [1000] }).toEqual(want);
  await inTheirPlaces({ admin, user: phone });
  await runEveryJob(admin);
  // A plugin finding out whether it may write leaves a file there for a moment.
  await expect.poll(() => now(admin, phone), { message: 'after every job again', timeout: 10_000 }).toEqual(want);
}
