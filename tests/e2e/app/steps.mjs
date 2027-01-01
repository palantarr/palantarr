// What a person does in the app once it's set up, by the words on its
// screens: the journeys' and the guides' pictures' steps alike.
import { expect, screen } from '@palantarr/e2e';

import { COVER, SCREEN as LIBRARY } from '../../../plugins/library/e2e/library.selectors.mjs';
import { INSPECTOR, INSPECTOR_HEAD } from '../specs/shell.selectors.mjs';

/** The book the journeys keep and read: the shelf's (shelf.mjs), under the
 *  name and address its plugin gives it. */
export const BOOK = { plugin: 'palantarr-http-directory', media_type: 'book', id: 'shelf:The%20Yellow%20Wallpaper.epub', title: 'The Yellow Wallpaper.epub' };
/** The plugins whose screens read a book with no server: the library's and the viewer's. */
const NEEDED = ['library', 'palantarr-reader'];
/** The viewer's own element, in its frame. */
const READER = 'palantarr-reader';
const PLAYER = 'palantarr-player';
/** The heads of what covers the whole height of the screen. */
export const PANEL_HEAD = INSPECTOR_HEAD;
export const VIEWER_HEAD = '.viewer-overlay-head';

/** Each title once: in the library, not on the shelves above it. */
export const IN_LIBRARY = `${COVER}:not(.shelf *)`;

/** The library of books, drawn. */
export const openBooks = (page) => openLibrary(page, 'book');

/** The library of `type`, drawn. */
export async function openLibrary(page, type) {
  await page.evaluate((of) => { location.hash = `#view?plugin=library&id=library&type=${of}`; }, type);
  const library = await screen(page, LIBRARY);
  await expect(library.locator(IN_LIBRARY).first()).toBeVisible();
  return library;
}

/** The book's panel, from its cover. */
export const openBook = (page, library) => openTitle(page, library, BOOK.title);

/** The panel of the title called `name`, from its cover. */
export async function openTitle(page, library, name) {
  await library.locator(IN_LIBRARY, { hasText: name }).click();
  const panel = page.locator(INSPECTOR);
  await expect(panel).toContainText(name);
  return panel;
}

/** Plays `name`, of `type`, until it's going: its `<audio>` or `<video>`. */
export async function play(page, type, name) {
  const panel = await openTitle(page, await openLibrary(page, type), name);
  await panel.getByRole('button', { name: 'Play', exact: true }).click();
  const media = (await screen(page, PLAYER)).locator('audio, video');
  await media.evaluate((m) => m.play());
  await expect.poll(() => media.evaluate((m) => m.currentTime), { message: `${name}, playing` }).toBeGreaterThan(0.2);
  return media;
}

/** Keeps the book open in `panel` on this device, until it says it is. */
export async function keepOffline(panel) {
  await panel.getByRole('button', { name: 'Keep offline' }).click();
  await expect(panel).toContainText(/Kept offline, /, { timeout: 60_000 });
}

/** Waits until this device runs the screens itself. */
export async function readyForOffline(page) {
  await expect.poll(() => page.evaluate(async () => {
    const { api } = await import('/lib/api.js');
    const { plugins } = await api.syncStatus();
    return ((plugins && plugins.items) || []).filter((p) => p.running).map((p) => p.plugin);
  }), { message: 'the plugins this device runs itself', timeout: 90_000 }).toEqual(expect.arrayContaining(NEEDED));
}

/** Reads the book open in `panel`: the viewer, once its page is there. */
export async function read(page, panel) {
  await panel.getByRole('button', { name: 'Read', exact: true }).click();
  const reader = await screen(page, READER);
  await expect(reader).toContainText(/Ch \d+\/\d+ · /);
  return reader;
}

/** The place the viewer says it's at: `Ch 2/5 · Page 1/9`. */
export const place = async (reader) => (await reader.innerText()).match(/Ch \d+\/\d+ · [^\n]+/)[0];

/** The next page, once it's shown. */
export async function turnPage(reader) {
  const before = await place(reader);
  await reader.getByRole('button', { name: 'Next →' }).click();
  await expect.poll(() => place(reader)).not.toBe(before);
}

/** `head` starts below the phone's status bar, which there is. */
export async function belowStatusBar(page, head) {
  const bar = () => page.evaluate(() => {
    const probe = document.body.appendChild(document.createElement('div'));
    probe.style.cssText = 'position:fixed;top:0;height:env(safe-area-inset-top, 0px)';
    const { height } = probe.getBoundingClientRect();
    probe.remove();
    return height;
  });
  await expect.poll(bar, { message: 'the status bar\'s height, as the page has it' }).toBeGreaterThan(0);
  // What's in it, not its own box: padding inside the head would do too.
  const top = () => page.locator(head).evaluate((node) => Math.min(...[...node.children].map((c) => c.getBoundingClientRect().top)));
  await expect.poll(top, { message: `the top of what's in ${head}` }).toBeGreaterThanOrEqual(await bar());
}

/** Closes the viewer. */
export async function closeReader(page) {
  await page.getByRole('button', { name: 'Close viewer' }).click();
  await expect(page.locator('.viewer-overlay')).toHaveCount(0);
}
