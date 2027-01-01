// The static demo (app.html?demo=1), served as GitHub Pages does: one title
// of each media type opened in the plugin that plays or reads it, and what a
// visitor changes, theirs for the visit. Needs what .github/scripts/
// demo-media.mjs builds.
import { test, expect } from '@playwright/test';
import { answerDialog, running, watchErrors } from '@palantarr/e2e';

import { cutAtSizes } from '../cut.mjs';
import { find, open, playsFrom, position } from './opening.mjs';

// What the page got wrong, unless a test says it isn't told by it.
const errors = new WeakMap();
test.beforeEach(({ page }) => { errors.set(page, watchErrors(page)); });
test.afterEach(({ page }) => { errors.get(page)?.expectNone(); });

/** Another visitor: a browser with nothing of this one's. */
const visitor = async (browser) => (await browser.newContext()).newPage();

test("the landing page's use cases have their pictures", async ({ page }) => {
  await page.goto('index.html');
  const pictures = page.locator('.use img');
  await expect(pictures).toHaveCount(5);
  for (const picture of await pictures.all()) {
    await picture.scrollIntoViewIfNeeded();
    await expect.poll(() => picture.evaluate((img) => img.naturalWidth)).toBeGreaterThan(1000);
  }
});

test('a book opens at its text', async ({ page }) => {
  const overlay = await open(page, 'The Time Machine', 'Read', 'Standard Ebooks');
  const reader = overlay.locator('palantarr-reader');
  await expect(reader).toContainText(/time machine/i);
  await expect(reader.locator('img').first(), 'black lettering on nothing, read on a dark page')
    .toHaveCSS('background-color', 'rgb(255, 255, 255)');
  const next = reader.getByRole('button', { name: 'Next →' });
  await expect(next, 'its buttons under the viewer\'s own head').toBeInViewport({ ratio: 1 });
  for (let turned = 0; turned < 3; turned++) await next.click();
  await expect(reader).toContainText('The Time Traveller');
  await page.screenshot({ path: test.info().outputPath('book.png') });
});

for (const [title, credit] of [['Pepper&Carrot', 'CC BY 4.0'], ['Hokusai Manga', 'Metropolitan Museum']]) {
  test(`${title} opens at a page`, async ({ page }) => {
    const overlay = await open(page, title, 'Read', credit);
    const img = overlay.locator('palantarr-reader img').first();
    await expect.poll(() => img.evaluate((i) => i.naturalWidth)).toBeGreaterThan(400);
    await page.screenshot({ path: test.info().outputPath('page.png') });
  });
}

test('a film plays, and plays from where it\'s moved to', async ({ page }) => {
  const overlay = await open(page, 'Frankenstein · J. Searle Dawley', 'Play', 'Public domain');
  await playsFrom(overlay.locator('video'), 60);
  await page.screenshot({ path: test.info().outputPath('film.png') });
});

/** Gives the demo's film a trailer and a featurette, listed before it, as
 *  its plugin might. */
async function withExtras(page) {
  await page.route('**/demo/media/index.json', async (route) => {
    const response = await route.fetch();
    const built = await response.json();
    const film = built.items['demo-films-music:movie:f1'];
    const { file } = built.items['demo-films-music:movie:f4'].recording;
    const extra = (kind) => ({ id: kind, filename: `${kind}.webm`, role: 'primary', content_type: 'video/webm', kind, file });
    film.assets = [extra('trailer'), extra('featurette'), ...film.assets];
    await route.fulfill({ response, json: built });
  });
}

test("a film opens on itself, its trailer and featurette there to pick, and only it has its place kept", async ({ page }) => {
  await withExtras(page);
  const overlay = await open(page, 'Frankenstein · J. Searle Dawley', 'Play', 'Public domain');
  const video = overlay.locator('video');
  const track = overlay.getByRole('combobox', { name: 'Select track' });
  const film = /frankenstein-1910-climax\.webm$/;
  const extra = /big-buck-bunny-disc\.webm$/;
  const place = () => page.evaluate(() => {
    const kept = JSON.parse(sessionStorage.getItem('palantarr-demo.library') || '{}');
    return ((kept.data || kept).places || []).find((p) => p.item_id === 'f1') || null;
  });
  const ends = () => video.evaluate((v) => new Promise((ended) => {
    v.addEventListener('ended', () => ended(), { once: true });
    v.currentTime = v.duration - 0.5;
  }));

  await expect(video).toHaveAttribute('src', film);
  await expect(track.getByRole('option')).toHaveText(['frankenstein-1910-climax.webm', 'Trailer · trailer.webm', 'Featurette · featurette.webm']);
  await playsFrom(video, 20);
  await video.evaluate((v) => v.pause());
  await expect.poll(async () => (await place())?.cursor).toMatch(/^0:2\d:1$/);
  const kept = await place();
  expect(kept.finished).toBe(false);

  for (const picked of ['Trailer · trailer.webm', 'Featurette · featurette.webm']) {
    await track.selectOption({ label: picked });
    await expect(video).toHaveAttribute('src', extra);
    await expect(track.locator('option:checked')).toHaveText(picked);
    await playsFrom(video, 5);
    await video.evaluate((v) => v.pause());
    await playsFrom(video, 8);
    await ends();
    await expect(track.locator('option:checked'), 'nothing plays after it').toHaveText(picked);
    expect(await place(), "the film's place as it was").toEqual(kept);
  }

  await track.selectOption('0');
  await expect(video).toHaveAttribute('src', film);
  await playsFrom(video, 10);
  await ends();
  await expect.poll(async () => (await place())?.finished, 'the film alone is all of it').toBe(true);
  await expect(video, 'it stays on the film').toHaveAttribute('src', film);
  await expect(track).toHaveValue('0');
});

test('a session is shown by a recording, said to be one, with what a real one needs', async ({ page }) => {
  const overlay = await open(page, 'Big Buck Bunny', 'Play', 'CC BY 3.0');
  const frame = overlay.frameLocator('iframe');
  await running(frame, 30_000);
  const player = frame.locator('palantarr-session-player');
  await expect(player.getByRole('status')).toHaveText('A recording');
  await expect(player).toContainText('This is a recording of a session, only to be watched.');
  await expect(player, 'what a real one needs').toContainText('On a server of your own');
  const video = player.locator('video');
  await expect.poll(() => video.evaluate((v) => v.videoWidth)).toBeGreaterThan(1000);
  await expect.poll(() => position(video), 'by itself').toBeGreaterThan(0);
  await playsFrom(video, 15);
  await page.screenshot({ path: test.info().outputPath('session.png') });
  expect(await cutAtSizes(page)).toEqual([]);
  await overlay.getByRole('button', { name: 'Close viewer' }).click();
  await expect(overlay).toHaveCount(0);
});

test('a session with no recording is refused as when a machine is full', async ({ page }) => {
  errors.delete(page); // the refusal is logged, as any is
  const overlay = await open(page, 'Test picture (demo)', 'Launch', 'demo');
  await expect(overlay.frameLocator('iframe').getByRole('button', { name: 'Retry' })).toBeVisible();
});

test('a recording plays', async ({ page }) => {
  await playsFrom((await open(page, 'Danse macabre', 'Play', 'National Jukebox')).locator('audio'), 30);
});

test('an audiobook\'s chapter goes on where it was left, for this visit only', async ({ page, browser }) => {
  const chapter = async (on) => (await open(on, 'Frankenstein; or The Modern Prometheus (1818)', 'Play', 'Cori Samuel')).locator('audio');
  await playsFrom(await chapter(page), 80);
  const closed = page.locator('.viewer-overlay');
  await closed.getByRole('button', { name: 'Close viewer' }).click();
  await expect(closed).toHaveCount(0);
  await page.reload();
  const again = await chapter(page);
  await expect.poll(() => position(again)).toBeGreaterThan(79);
  const fresh = await chapter(await visitor(browser));
  await expect.poll(() => fresh.evaluate((m) => m.readyState)).toBeGreaterThan(0);
  expect(await position(fresh)).toBeLessThan(79);
});

test('a game runs', async ({ page }) => {
  // The emulator asks its own site for its version and for a wake lock, both
  // refused to a framed screen, and logs that.
  errors.delete(page);
  const overlay = await open(page, 'µCity', 'Launch', 'GPL 3.0');
  const frame = overlay.frameLocator('iframe');
  await running(frame, 40_000);
  await expect(frame.getByRole('button', { name: 'Save State' })).toBeAttached({ timeout: 40_000 });
  await page.waitForTimeout(4000);
  await page.screenshot({ path: test.info().outputPath('game.png') });
});

test('a request and a follow show for the visit, through a reload, and not in another', async ({ page, browser }) => {
  const asked = async (on) => {
    const panel = (await find(on, 'Moby-Dick')).locator('palantarr-request-button');
    await expect(panel.getByRole('button').first()).toBeVisible();
    return panel;
  };
  const button = await asked(page);
  await button.getByRole('button', { name: 'Follow', exact: true }).click();
  await expect(button.getByRole('button', { name: 'Following', exact: true })).toBeVisible();
  await button.getByRole('button', { name: 'Request', exact: true }).click();
  await expect(button).toContainText('Requested');
  await page.reload();
  await expect((await asked(page)).getByRole('button', { name: 'Request', exact: true })).toHaveCount(0);
  await expect((await asked(await visitor(browser))).getByRole('button', { name: 'Request', exact: true })).toBeVisible();
});

test('a setting holds for the visit, and leaves nothing in the browser', async ({ page, browser }) => {
  const theme = (on) => on.evaluate(() => document.documentElement.dataset.theme);
  const chosen = async (on) => {
    await on.goto('app.html?demo=1#home');
    await on.locator('#search-btn').click();
    await on.locator('#palette .palette-item').filter({ hasText: 'Your settings' }).click();
    return on.getByRole('dialog').getByRole('combobox', { name: 'Theme', exact: true });
  };
  await (await chosen(page)).selectOption('light');
  await expect.poll(() => theme(page)).toBe('light');
  // Shown at once, and kept a moment after.
  await expect.poll(() => page.evaluate(() => JSON.stringify(sessionStorage))).toContain('light');
  await page.reload();
  await expect.poll(() => theme(page)).toBe('light');
  expect(await page.evaluate(() => Object.keys(localStorage))).toEqual([]);
  await expect(await chosen(await visitor(browser))).not.toHaveValue('light');
});

test('what needs a server says so', async ({ page }) => {
  const panel = await find(page, 'The Time Machine');
  await panel.getByRole('button', { name: 'Request removal' }).click();
  await answerDialog(page, 'Read it');
  await expect(page.getByText('not in the demo: it needs a server')).toBeVisible();
});
