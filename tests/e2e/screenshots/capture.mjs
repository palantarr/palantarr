// Captures the docs' screenshots (docs/assets/screenshots/*.png and
// assets/screenshot.png) and plugin listing screenshots (registry/screenshots/*.png)
// against the static demo (app.html?demo=1), using @palantarr/e2e and the
// specs' selector modules.
import { copyFileSync, mkdirSync } from 'node:fs';
import path from 'node:path';

import { test } from '@playwright/test';
import { expect, openView, screen } from '@palantarr/e2e';

import { openLibrary } from '../android/steps.mjs';
import { open, playsFrom } from '../demo/opening.mjs';
import { HEADING, SIDEBAR } from '../specs/screens.selectors.mjs';
import {
  DIALOG, DOCS_BUTTON, DOCS_CARD, DOCTOR_CHECKING, DOCTOR_ROW, HEALTH_LABEL, HOME_WIDGET, HOME_WIDGET_CARD,
} from '../specs/shell.selectors.mjs';
import { COVER as LIBRARY_COVER, SCREEN as LIBRARY_SCREEN } from '../../../plugins/library/e2e/library.selectors.mjs';
import {
  EVENT as CALENDAR_EVENT, SCREEN as CALENDAR_SCREEN, TITLE as CALENDAR_TITLE,
} from '../../../plugins/calendar/e2e/calendar.selectors.mjs';
import {
  REQUEST_SCREEN, ROW as REQUESTS_ROW, SCREEN as REQUESTS_SCREEN,
} from '../../../plugins/palantarr-requests/e2e/requests.selectors.mjs';
import {
  CARD as REPORTS_CARD, PREVIEW as REPORTS_PREVIEW, REPORTS as REPORTS_SCREEN, RUNNING as REPORTS_RUNNING,
} from '../../../plugins/reports/e2e/reports.selectors.mjs';
import { CARD as STORE_CARD, SCREEN as STORE_SCREEN } from '../../../plugins/registry/e2e/store.selectors.mjs';
import { BOX as SEARCH_BOX, SCREEN as SEARCH_SCREEN } from '../../../plugins/search/e2e/search.selectors.mjs';
import { SCREEN as INBOX_SCREEN } from '../../../plugins/inbox/e2e/inbox.selectors.mjs';
import { SCREEN as SHELF_SCREEN } from '../../../plugins/demo-books/e2e/shelf.selectors.mjs';
import { CONSOLES_SCREEN, PLAY_LOG_SCREEN } from '../../../plugins/demo-games/e2e/games.selectors.mjs';
import { REGISTRY_SHOTS, REPO, SHOTS, settled, shoot } from './shooting.mjs';

const README_SHOT = path.join(REPO, 'assets/screenshot.png');

async function shootWidget(page, text, name) {
  const card = page.locator(HOME_WIDGET_CARD).filter({ hasText: text }).first();
  await expect(card).toBeVisible();
  await card.screenshot({ path: path.join(REGISTRY_SHOTS, `${name}.png`) });
}

test('capture documentation and plugin listing screenshots', async ({ page }) => {
  mkdirSync(SHOTS, { recursive: true });
  mkdirSync(REGISTRY_SHOTS, { recursive: true });

  // Home (?demo=1 sets sessionStorage for the rest of the session).
  await page.goto('/app.html?demo=1#home');
  await expect(page.locator(SIDEBAR)).toBeVisible();
  await expect(page.locator(HEADING).first()).toBeVisible();
  await expect(page.locator(HOME_WIDGET).first()).toBeVisible();
  await expect(page.locator(HEALTH_LABEL)).not.toHaveText(DOCTOR_CHECKING);
  await settled(page);
  const home = await shoot(page, 'home');
  copyFileSync(home, README_SHOT);

  // Plugin Home widget screenshots.
  await shootWidget(page, 'Comics', 'library-sizes-widget');
  await shootWidget(page, 'Coming up', 'calendar-coming-up-widget');
  await shootWidget(page, 'Open requests', 'palantarr-requests-open-widget');
  await shootWidget(page, 'Latest requests', 'palantarr-requests-latest-widget');
  await shootWidget(page, 'Books wanted (demo)', 'demo-books-wanted-widget');
  await shootWidget(page, 'Recently played (demo)', 'demo-games-recently-played-widget');

  // Library.
  await openView(page, 'library', 'library');
  const library = await screen(page, LIBRARY_SCREEN);
  await expect(library.locator(LIBRARY_COVER).first()).toBeVisible();
  await settled(page, library);
  await shoot(page, 'library');
  await shoot(page, 'library-view', REGISTRY_SHOTS);

  // Calendar.
  await openView(page, 'calendar', 'calendar');
  const calendar = await screen(page, CALENDAR_SCREEN);
  await expect(calendar.locator(CALENDAR_TITLE)).toBeVisible();
  await expect(calendar.locator(CALENDAR_EVENT).first()).toBeVisible();
  await settled(page, calendar);
  await shoot(page, 'calendar');
  await shoot(page, 'calendar-view', REGISTRY_SHOTS);

  // Requests & Request media.
  await openView(page, 'palantarr-requests', 'requests');
  const requests = await screen(page, REQUESTS_SCREEN);
  await expect(requests.locator(REQUESTS_ROW).first()).toBeVisible();
  await settled(page, requests);
  await shoot(page, 'requests');
  await shoot(page, 'palantarr-requests-view', REGISTRY_SHOTS);

  await openView(page, 'palantarr-requests', 'request');
  const reqSearch = await screen(page, REQUEST_SCREEN);
  await expect(reqSearch).toBeVisible();
  await settled(page, reqSearch);
  await shoot(page, 'palantarr-requests-request-view', REGISTRY_SHOTS);

  // Reports.
  await openView(page, 'reports', 'reports');
  const reports = await screen(page, REPORTS_SCREEN);
  await expect(reports.locator(REPORTS_CARD).first()).toBeVisible();
  await expect(reports.locator(REPORTS_PREVIEW)).not.toBeEmpty();
  await expect(reports.locator(REPORTS_PREVIEW)).not.toContainText(REPORTS_RUNNING);
  await settled(page, reports);
  await shoot(page, 'reports');
  await shoot(page, 'reports-view', REGISTRY_SHOTS);

  // Search.
  await openView(page, 'search', 'search', { q: 'the' });
  const search = await screen(page, SEARCH_SCREEN);
  await expect(search.getByLabel(SEARCH_BOX)).toBeVisible();
  await settled(page, search);
  await shoot(page, 'search-view', REGISTRY_SHOTS);

  // Inbox.
  await openView(page, 'inbox', 'inbox');
  const inbox = await screen(page, INBOX_SCREEN);
  await expect(inbox).toBeVisible();
  await settled(page, inbox);
  await shoot(page, 'inbox-view', REGISTRY_SHOTS);

  // Demo books & Demo games views.
  await openView(page, 'demo-books', 'shelf');
  const shelf = await screen(page, SHELF_SCREEN);
  await expect(shelf).toBeVisible();
  await settled(page, shelf);
  await shoot(page, 'demo-books-view', REGISTRY_SHOTS);

  await openView(page, 'demo-games', 'consoles');
  const consoles = await screen(page, CONSOLES_SCREEN);
  await expect(consoles).toBeVisible();
  await settled(page, consoles);
  await shoot(page, 'demo-games-consoles-view', REGISTRY_SHOTS);

  await openView(page, 'demo-games', 'play-log');
  const playLog = await screen(page, PLAY_LOG_SCREEN);
  await expect(playLog).toBeVisible();
  await settled(page, playLog);
  await shoot(page, 'demo-games-play-log-view', REGISTRY_SHOTS);

  // Plugins.
  await page.goto('/app.html#plugins');
  const store = await screen(page, STORE_SCREEN);
  await expect(store.locator(STORE_CARD).first()).toBeVisible();
  await settled(page, store);
  await shoot(page, 'plugins');
  await shoot(page, 'registry-view', REGISTRY_SHOTS);

  // Doctor.
  await page.goto('/app.html#doctor');
  await expect(page.locator(HEADING).first()).toBeVisible();
  await expect(page.locator(DOCTOR_ROW).first()).toBeVisible();
  await expect(page.getByText(DOCTOR_CHECKING)).toHaveCount(0);
  await settled(page);
  await shoot(page, 'doctor');

  // Documentation viewer.
  await page.locator(DOCS_BUTTON).click();
  const docs = page.locator(DIALOG);
  await expect(docs).toBeVisible();
  await expect(docs.locator(DOCS_CARD).first()).toBeVisible();
  await settled(page, docs);
  await shoot(page, 'docs');
});

// What needs the demo's own media (.github/scripts/demo-media.mjs): each
// viewer with a title open, and each sample library.

/** Opens `row` as the demo's specs do, and shoots it once `ready`. */
async function shootOpen(page, [row, verb, credit], name, ready) {
  const overlay = await open(page, row, verb, credit);
  await ready(overlay);
  return shoot(page, name, REGISTRY_SHOTS);
}

test('the reader, with a book and a comic open', async ({ page }) => {
  await shootOpen(page, ['The Time Machine', 'Read', 'Standard Ebooks'], 'palantarr-reader-book', async (overlay) => {
    const reader = overlay.locator('palantarr-reader');
    const next = reader.getByRole('button', { name: 'Next →' });
    await expect(reader).toContainText(/time machine/i);
    for (let turned = 0; turned < 3; turned++) await next.click();
    await expect(reader).toContainText('The Time Traveller');
  });
  await shootOpen(page, ['Pepper&Carrot', 'Read', 'CC BY 4.0'], 'palantarr-reader-comic', async (overlay) => {
    const img = overlay.locator('palantarr-reader img').first();
    await expect.poll(() => img.evaluate((i) => i.naturalWidth)).toBeGreaterThan(400);
  });
});

test('the player, with a film open', async ({ page }) => {
  await shootOpen(page, ['Frankenstein · J. Searle Dawley', 'Play', 'Public domain'], 'palantarr-player-film', async (overlay) => {
    await playsFrom(overlay.locator('video'), 60);
  });
});

test('the emulator, with a game running', async ({ page }) => {
  const game = await shootOpen(page, ['µCity', 'Launch', 'GPL 3.0'], 'emulatorjs-game', async (overlay) => {
    const frame = overlay.frameLocator('iframe');
    await expect(frame.getByRole('button', { name: 'Save State' })).toBeAttached({ timeout: 40_000 });
    // Past its first, blank frames.
    await page.waitForTimeout(6000);
  });
  copyFileSync(game, path.join(SHOTS, 'game.png'));
});

for (const [name, type] of [['demo-films-music-view', 'movie'], ['demo-manga-comics-view', 'comic'], ['demo-sessions-view', 'demo-screen']]) {
  test(`${name}: its titles in the library`, async ({ page }) => {
    await page.goto('/app.html?demo=1#home');
    await expect(page.locator(SIDEBAR)).toBeVisible();
    await settled(page, await openLibrary(page, type));
    await shoot(page, name, REGISTRY_SHOTS);
  });
}
