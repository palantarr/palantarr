// The installed app's journeys with a server that has no login.
import { ORIGIN, SERVER, expect, test } from '../app.mjs';
import { PROFILE_BRAND, SETUP, agreeTo, answer, chooseCopy, lookFor } from '../../specs/setup.steps.mjs';
import { HEADING } from '../../specs/shell.selectors.mjs';
import { COVER } from '../../../../plugins/library/e2e/library.selectors.mjs';
import { BOOK, IN_LIBRARY, closeReader, keepOffline, openBook, openBooks, place, read, readyForOffline, turnPage } from '../steps.mjs';

/** The reader's ready-made frontend, enabled: whom an invite is to. */
async function reading(request) {
  const made = await request.post('/api/v1/frontends/premade/palantarr-reader/reading', { data: { clone: false } });
  expect(made.ok()).toBe(true);
  return (await made.json()).slug;
}

test('setup_opens_the_app', async ({ app }) => {
  const { page } = app;
  await lookFor(page, SERVER);
  await agreeTo(page, SERVER);
  await chooseCopy(page, true);
  await answer(page, 'Open it');
  await expect(page.locator(HEADING).first()).toHaveText('Home');
  await expect(page.locator(SETUP)).toHaveCount(0);
  await openBooks(page);
});

test('setup without a copy opens the server\'s own page, and so does the next start', async ({ app }) => {
  await lookFor(app.page, SERVER);
  await agreeTo(app.page, SERVER);
  await chooseCopy(app.page, false);
  await answer(app.page, 'Open it');
  await expect(app.page).toHaveURL(new RegExp(`^${ORIGIN}/`));
  await expect(app.page.locator(HEADING).first()).toHaveText('Home');
  await app.restart();
  await expect(app.page).toHaveURL(new RegExp(`^${ORIGIN}/`));
  await expect(app.page.locator(HEADING).first()).toHaveText('Home');
});

test('an_invite_opens_its_profile', async ({ app, request }) => {
  const { page } = app;
  const slug = await reading(request);
  await lookFor(page, `${ORIGIN}/invite/${slug}`);
  await agreeTo(page, SERVER, slug);
  await chooseCopy(page, true);
  await answer(page, 'Open it');
  await expect(page.locator(PROFILE_BRAND)).toBeVisible();
  await expect(page).toHaveURL(new RegExp(`#f/${slug}$`));
  await expect(page.locator('body')).toHaveClass(/portal-mode/);
  await expect(page.frameLocator('main iframe').locator(COVER).first()).toBeVisible();
});

test('a_framed_screen_has_the_apps_look', async ({ app }) => {
  await app.setUpAs({ mode: 'client', server: ORIGIN, keep_copy: true });
  const library = await openBooks(app.page);
  /** What an element of the app's look has, read where it is. */
  const look = (node) => {
    const { fontFamily, color } = getComputedStyle(node);
    return { fontFamily, color, accent: getComputedStyle(document.documentElement).getPropertyValue('--accent-primary').trim() };
  };
  const shell = await app.page.locator('main').evaluate(look);
  expect(shell.accent).not.toBe('');
  expect(await library.evaluate(look)).toEqual(shell);
  // Side by side, as the look lays covers out: none is as wide as the screen.
  const widths = await library.locator(COVER).evaluateAll((covers) => covers.map((c) => c.offsetWidth / innerWidth));
  expect(Math.max(...widths)).toBeLessThan(0.5);
  expect(app.errors.filter((e) => e.includes('Content Security Policy'))).toEqual([]);
});

test('a long title stays inside its cover', async ({ app }) => {
  await app.setUpAs({ mode: 'client', server: ORIGIN, keep_copy: true });
  const library = await openBooks(app.page);
  const long = library.locator(IN_LIBRARY, { hasText: 'Frankenstein; or, The Modern Prometheus' }).locator('.cover-title');
  const { cut, overflow, past } = await long.evaluate((title) => ({
    cut: title.scrollWidth > title.offsetWidth,
    overflow: getComputedStyle(title).overflowX,
    past: title.getBoundingClientRect().right - title.closest('button').getBoundingClientRect().right,
  }));
  expect(past, 'how far it goes past its cover').toBeLessThanOrEqual(0.5);
  expect(overflow).toBe('hidden');
  expect(cut, 'too long for its cover, so cut').toBe(true);
});

test('a_kept_title_opens_with_the_server_stopped', async ({ app, server, request }) => {
  test.slow();
  await app.setUpAs({ mode: 'client', server: ORIGIN, keep_copy: true });
  await keepOffline(await openBook(app.page, await openBooks(app.page)));
  await readyForOffline(app.page);

  let cursor;
  await test.step('read with the server stopped, the app opened anew', async () => {
    await server.stop();
    await app.restart();
    const panel = await openBook(app.page, await openBooks(app.page));
    let reader = await read(app.page, panel);
    await turnPage(reader);
    await turnPage(reader);
    const left = await place(reader);
    await closeReader(app.page);
    const [chapter, at] = left.match(/^Ch (\d+)\/\d+ · \w+ (\d+)/).slice(1).map(Number);
    cursor = `${chapter - 1}:${at - 1}`;
    // Still no server: the place is the device's own to give, and opens it there.
    const here = () => app.page.evaluate(async ({ plugin, media_type, id }) => {
      const { api } = await import('/lib/api.js');
      return (await api.itemProgress(plugin, media_type, id)).items[0]?.cursor;
    }, BOOK);
    await expect.poll(here, { message: 'the place the device has' }).toBe(cursor);
    reader = await read(app.page, panel);
    expect(await place(reader)).toBe(left);
    await closeReader(app.page);
  });

  await test.step('its place goes to the server once it is back', async () => {
    await server.start();
    const there = async () => {
      const said = await (await request.get(`/api/v1/progress/${BOOK.plugin}/${BOOK.media_type}/${encodeURIComponent(BOOK.id)}`)).json();
      return said.items ? said.items[0]?.cursor : said.error;
    };
    await expect.poll(there, { message: 'the place the server has', timeout: 90_000 }).toBe(cursor);
  });
});
