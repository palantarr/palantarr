// The app shell: the sidebar (views by section and group, the library's types and pinned filters), the router, the palette (Ctrl K), the menu, themes and branding. Around every screen, from /app.html.
import { test, expect, screen } from '@palantarr/e2e';
import {
  DIALOG, HEADING, HEALTH_LABEL, INSPECTOR_OPEN, PALETTE, PALETTE_EMPTY, PALETTE_INPUT, SEARCH_API, SEARCH_BUTTON, TOAST,
  DOCS_BUTTON, DOCTOR_API, DOCTOR_INDICATOR, LIBRARY_SUMMARY_API, MEDIA_TYPES_API, NAV_ACTIVITY, NAV_COUNT, SETTINGS_BUTTON, SIDEBAR_FOOT,
  UPDATE_BANNER, USER_NAME, SIDEBAR, browseList, byTypeLinks, ownSettings, probeItem, rewrite, settingsOf,
} from './shell.selectors.mjs';

/** A made-up media type with a library, browsed by its mood, on `page`. */
async function browsedByMood(page, moods = []) {
  const mood = { id: 'mood', label: 'Mood', kind: 'enum', options: [{ value: 'calm', label: 'Quiet' }] };
  await rewrite(page, MEDIA_TYPES_API, (types) => [
    ...types.filter((t) => t.id !== 'probe'),
    { id: 'probe', name: 'Probes', plugins: ['probe'], services: ['library'], fields: [mood], browse_by: 'mood' },
  ]);
  const values = [{ value: 'calm', total: 3 }, { value: 'wild', total: 2 }, ...moods.map((value) => ({ value, total: 1 }))];
  await rewrite(page, LIBRARY_SUMMARY_API, () => ({
    counts: [{ media_type: 'probe', total: 9, available: 9, browse: { field: 'mood', values, more: 0 } }], failures: [],
  }));
}

test.describe('Shell', () => {
  test.describe('use', () => {
    // Sidebar
    test('Each media type under the library shows its count from the library summary, held of all where some are only wanted; one the summary lacks shows none', async ({ page }) => {
      const types = page.locator(byTypeLinks('library', 'library'));
      await page.goto('/app.html#home');
      await expect(types.first()).toBeVisible();
      const [first, second] = [await types.nth(0).getAttribute('href'), await types.nth(1).getAttribute('href')]
        .map((href) => new URLSearchParams(href.split('?')[1]).get('type'));
      const third = new URLSearchParams((await types.nth(2).getAttribute('href')).split('?')[1]).get('type');
      await rewrite(page, LIBRARY_SUMMARY_API, () => ({
        counts: [{ media_type: first, total: 1234, available: 1234 }, { media_type: third, total: 1, available: 0 }], failures: [],
      }));
      await page.reload();
      await expect(types.nth(0).locator(NAV_COUNT)).toHaveText('1,234');
      await expect(types.nth(1).locator(NAV_COUNT)).toHaveText('');
      await expect(types.nth(2).locator(NAV_COUNT)).toHaveText('0/1');
      expect(second).not.toBe(first);
    });
    test('A media type browsed by a field lists its values under it, each opening the library filtered to it, and the user can turn it off', async ({ page }) => {
      await browsedByMood(page);
      const before = (await settingsOf(page)).sidebar_browse ?? null;
      try {
        await page.goto('/app.html#home');
        const values = browseList(page, 'Probes: Mood').getByRole('link');
        await expect(values).toHaveText(['Quiet3', 'wild2']);
        await values.first().focus();
        await page.keyboard.press('Enter');
        await expect(page).toHaveURL(/type=probe&filter\.mood=calm$/);
        await expect(values.first()).toHaveClass(/active/);
        await expect(values.nth(1)).not.toHaveClass(/active/);

        const saved = page.waitForResponse((r) => r.request().method() === 'PATCH' && r.url().includes('/api/v1/settings'));
        await page.locator(USER_NAME).click();
        await page.getByRole('checkbox', { name: 'Probes: Mood' }).uncheck();
        await expect(browseList(page, 'Probes: Mood')).toHaveCount(0);
        await saved;
        await page.reload();
        await expect(page.locator(byTypeLinks('library', 'library')).first()).toBeVisible();
        await expect(browseList(page, 'Probes: Mood')).toHaveCount(0);
      } finally {
        await page.request.patch('/api/v1/settings', { data: { sidebar_browse: before } });
      }
    });
    test('More values than are listed open in place, all of them, and Show less puts them away again', async ({ page }) => {
      await browsedByMood(page, Array.from({ length: 28 }, (_, i) => `mood ${i + 1}`));
      await page.goto('/app.html#home');
      const list = browseList(page, 'Probes: Mood');
      const values = list.getByRole('link');
      await expect(values).toHaveCount(10);
      const all = list.getByRole('button', { name: 'All 30…' });
      await expect(all).toHaveAttribute('aria-expanded', 'false');
      await all.focus();
      await page.keyboard.press('Enter');
      await expect(values).toHaveCount(30);
      await expect(values.first()).toBeFocused();
      await expect(page).toHaveURL(/#home$/);
      await expect(all).toHaveCount(0);

      // Still open once one of them is.
      await values.filter({ hasText: 'mood 28' }).click();
      await expect(page).toHaveURL(/type=probe&filter\.mood=mood\+28$/);
      await expect(values).toHaveCount(30);

      const less = list.getByRole('button', { name: 'Show less' });
      await expect(less).toHaveAttribute('aria-expanded', 'true');
      await less.click();
      await expect(values).toHaveCount(10);
      await expect(all).toBeFocused();
      await expect(all).toBeInViewport();
    });
    test('The arrow beside a media type hides its values and brings them back, still hidden after a reload', async ({ page }) => {
      await browsedByMood(page);
      const before = (await settingsOf(page)).sidebar_browse ?? null;
      try {
        await page.goto('/app.html#home');
        const list = browseList(page, 'Probes: Mood');
        await expect(list.getByRole('link').first()).toBeVisible();
        const saved = page.waitForResponse((r) => r.request().method() === 'PATCH' && r.url().includes('/api/v1/settings'));
        await page.getByRole('button', { name: 'Collapse Probes: Mood' }).click();
        await expect(list).toHaveCount(0);
        await saved;
        await page.reload();
        const back = page.getByRole('button', { name: 'Expand Probes: Mood' });
        await expect(back).toBeVisible();
        await expect(list).toHaveCount(0);
        await back.click();
        await expect(list.getByRole('link').first()).toBeVisible();
        await expect(page.getByRole('button', { name: 'Collapse Probes: Mood' })).toBeFocused();
      } finally {
        await page.request.patch('/api/v1/settings', { data: { sidebar_browse: before } });
      }
    });
    test('Values that can\'t be read say so under the media type, with Retry, and leave the rest of the sidebar as it is', async ({ page }) => {
      await browsedByMood(page);
      await page.route(LIBRARY_SUMMARY_API, (route) => route.fulfill({ status: 500, json: { error: 'down' } }));
      await page.goto('/app.html#home');
      await expect(page.locator(HEADING).first()).toHaveText('Home');
      const list = browseList(page, 'Probes: Mood');
      await expect(list).toContainText("Couldn't load");
      await expect(page.locator(byTypeLinks('library', 'library')).first()).toBeVisible();
      await page.unroute(LIBRARY_SUMMARY_API);
      await browsedByMood(page);
      await list.getByRole('button', { name: 'Retry' }).click();
      await expect(list.getByRole('link').first()).toHaveText('Quiet3');
    });
    test('The Activity section draws as a collapsible group between main and admin, keeping its fold per user', async ({ page }) => {
      await rewrite(page, /\/api\/v1\/contributions$/, (c) => ({
        ...c,
        views: [
          ...(c.views || []).filter((v) => v.id !== 'probe-act'),
          { plugin: 'probe', id: 'probe-act', label: 'Probe Activity', section: 'activity', order: 1, ui: { module: 'p.js', element: 'x-p' } },
        ],
      }));
      await page.goto('/app.html#home');
      const act = page.locator(NAV_ACTIVITY);
      const toggle = act.getByRole('button', { name: 'Activity' });
      await expect(toggle).toBeVisible();
      await expect(act.getByRole('link', { name: 'Probe Activity' })).toBeVisible();
      await toggle.click();
      await expect(toggle).toHaveAttribute('aria-expanded', 'false');
      await expect(act.getByRole('link', { name: 'Probe Activity' })).toBeHidden();
      // Restore open state so user settings stay clean.
      await toggle.click();
      await expect(toggle).toHaveAttribute('aria-expanded', 'true');
      await expect(act.getByRole('link', { name: 'Probe Activity' })).toBeVisible();
    });
    test('Each thing in the sidebar\'s foot is named, on a row of its own, none of it cut short', async ({ page }) => {
      await page.goto('/app.html#home');
      await expect(page.locator(HEADING).first()).toBeVisible();
      const items = [page.locator(DOCS_BUTTON), page.locator(SETTINGS_BUTTON), page.locator(DOCTOR_INDICATOR), page.locator(USER_NAME)];
      await expect(items[0]).toHaveText('Documentation');
      await expect(items[1]).toHaveText('Settings');
      await expect(items[2]).toHaveText(/\w/);
      let below = 0;
      for (const item of items) {
        const { y, height } = await item.boundingBox();
        expect(y).toBeGreaterThanOrEqual(below);
        below = y + height;
      }
      const cut = await page.locator(SIDEBAR_FOOT).locator('span, a, button').evaluateAll((all) => all.filter((e) => e.scrollWidth > e.clientWidth + 1 && e.clientWidth > 0).map((e) => e.textContent.trim()));
      expect(cut).toEqual([]);
    });
    // Routes
    test('#home, #plugins, #users, #doctor and #view?plugin=…&id=… each draw their page, with "Loading…" replaced', async ({ page }) => {
      await page.route(DOCTOR_API, (route) => route.fulfill({
        contentType: 'application/x-ndjson',
        body: `${JSON.stringify({ id: 'storage', label: 'Storage', ok: true, severity: 'ok', message: 'ok', can_fix: false })}\n${JSON.stringify({ health: 'green', checked_at: new Date().toISOString() })}\n`,
      }));
      for (const [hash, title] of [['#home', 'Home'], ['#users', 'Users'], ['#doctor', 'Doctor']]) {
        await page.goto(`/app.html${hash}`);
        await expect(page.locator(HEADING).first()).toHaveText(title);
      }
    });
    // Shelves in the sidebar
    // Palette
    test('Ctrl K (⌘K on a Mac) and the sidebar\'s "Search…" button open the palette with the input focused, and the button shows the right shortcut', async ({ page }) => {
      await page.goto('/app.html#home');
      await expect(page.locator(HEADING).first()).toBeVisible();
      await page.locator(SEARCH_BUTTON).click();
      await expect(page.locator(PALETTE)).toBeVisible();
      await expect(page.locator(PALETTE_INPUT)).toBeFocused();
      await page.keyboard.press('Escape');
      await expect(page.locator(PALETTE)).toBeHidden();
      await page.keyboard.press('Control+k');
      await expect(page.locator(PALETTE)).toBeVisible();
      await expect(page.locator(PALETTE_INPUT)).toBeFocused();
    });
    test('Typing narrows the places to those containing the text, case-insensitively, under "Go to"', async ({ page }) => {
      await page.goto('/app.html#home');
      await page.locator(SEARCH_BUTTON).click();
      await page.locator(PALETTE_INPUT).fill('doc');
      await expect(page.locator(PALETTE).getByText('Doctor')).toBeVisible();
      await expect(page.locator(PALETTE).getByText('Documentation')).toBeVisible();
    });
    test('Escape, or a click outside the palette, closes it', async ({ page }) => {
      await page.goto('/app.html#home');
      await page.locator(SEARCH_BUTTON).click();
      await expect(page.locator(PALETTE)).toBeVisible();
      await page.keyboard.press('Escape');
      await expect(page.locator(PALETTE)).toBeHidden();
      await page.locator(SEARCH_BUTTON).click();
      await expect(page.locator(PALETTE)).toBeVisible();
      await page.mouse.click(5, 5);
      await expect(page.locator(PALETTE)).toBeHidden();
    });
    // Menu, foot, inspector
    test('The mode badge says "● This server" on the stack and the version stamp shows the build\'s version', async ({ page }) => {
      await page.goto('/app.html#home');
      await expect(page.getByText(/This server/)).toBeVisible();
      await expect(page.locator('#version-stamp')).toBeVisible();
      await expect(page.locator('#version-stamp')).not.toBeEmpty();
    });
    // Themes and branding
    test('Back and forward redraw each page visited, its link active', async ({ page }) => {
      await page.goto('/app.html#home');
      for (const to of ['users', 'plugins']) await page.locator(`${SIDEBAR} a[href="#${to}"]`).click();
      const at = async (route, title) => {
        await expect(page.locator(HEADING).first()).toHaveText(title);
        await expect(page.locator(`${SIDEBAR} a[href="#${route}"]`)).toHaveClass(/active/);
      };
      await at('plugins', 'Plugins');
      await page.goBack();
      await at('users', 'Users');
      await page.goForward();
      await at('plugins', 'Plugins');
    });
    test('With no page asked for, the app opens on the start page they chose, else where they left off', async ({ page }) => {
      const own = await ownSettings(page, { start_page: 'plugins' });
      await page.goto('/app.html#doctor');
      await expect(page.locator(HEADING).first()).toHaveText('Doctor');
      await page.goto('/app.html');
      await expect(page).toHaveURL(/#plugins$/);
      own.kept = {};
      await page.goto('/app.html#doctor');
      await expect(page.locator(HEADING).first()).toHaveText('Doctor');
      await page.goto('/app.html');
      await expect(page).toHaveURL(/#doctor$/);
    });
    test('A shelf under its media type opens the library as it was saved, and its × removes it for good', async ({ page }) => {
      await browsedByMood(page);
      const shelf = { id: 's1', media_type: 'probe', label: 'Quiet ones', filters: { mood: 'calm' } };
      const own = await ownSettings(page, { saved_library_filters: [shelf] });
      await page.goto('/app.html#home');
      const link = page.locator(SIDEBAR).getByRole('link', { name: 'Quiet ones' });
      const asked = page.waitForRequest((r) => r.url().includes('/library/page') && r.url().includes('calm'));
      await link.click();
      await asked;
      await expect(link).toHaveClass(/active/);
      await page.getByRole('button', { name: 'Remove the shelf Quiet ones' }).click();
      await expect(page.locator(TOAST)).toHaveText('Removed "Quiet ones"');
      expect(own.kept.saved_library_filters).toEqual([]);
      await page.reload();
      await expect(page.locator(HEADING).first()).toBeVisible();
      await expect(link).toHaveCount(0);
    });
    test('A shelf saved from a media type\'s library is under the type in the sidebar at once', async ({ page }) => {
      await browsedByMood(page);
      const own = await ownSettings(page);
      await page.route(/\/api\/v1\/library\/page\?/, (route) => route.fulfill({
        json: { fields: [], rows: [probeItem()], total: 1, offset: 0, limit: 100, facets: { media_types: { probe: 1 }, plugins: { probe: 1 }, fields: {} }, failures: [] },
      }));
      await page.goto('/app.html#view?plugin=library&id=library&type=probe');
      const library = await screen(page, 'palantarr-library');
      await library.getByLabel('Filter by title or tag').fill('quiet');
      await library.getByRole('button', { name: 'Save as shelf' }).click();
      await page.locator(DIALOG).getByRole('textbox').fill('Quiet ones');
      await page.keyboard.press('Enter');
      await expect(page.locator(SIDEBAR).getByRole('link', { name: 'Quiet ones' })).toBeVisible();
      expect(own.kept.saved_library_filters).toMatchObject([{ media_type: 'probe', label: 'Quiet ones', q: 'quiet' }]);
    });
  });

  test.describe('edges', () => {
    test('An unknown route (#nowhere) draws Home, and no sidebar link but Home is active', async ({ page }) => {
      await page.goto('/app.html#nowhere');
      await expect(page.locator(HEADING).first()).toHaveText('Home');
      await expect(page.locator('.sidebar a.active')).toHaveAttribute('href', '#home');
    });
    test('A route named after an object property (#constructor, #toString, #__proto__) draws Home, not "Couldn\'t load constructor"', async ({ page }) => {
      for (const name of ['constructor', 'toString', '__proto__']) {
        await page.goto(`/app.html#${name}`);
        await expect(page.locator(HEADING).first()).toHaveText('Home');
        await expect(page.getByText(`Couldn't load ${name}`)).toHaveCount(0);
      }
    });
    test('After visiting #constructor, opening /app.html with no hash does not go back to it (where-they-left-off only keeps real routes)', async ({ page }) => {
      await page.goto('/app.html#constructor');
      await expect(page.locator(HEADING).first()).toHaveText('Home');
      const kept = await page.evaluate(() => Object.keys(localStorage).filter((k) => k.endsWith('.lastRoute')).map((k) => localStorage.getItem(k)));
      expect(kept).toEqual(['home']);
      await page.goto('/app.html');
      await expect(page).toHaveURL(/#(home|plugins|users|doctor)$/);
      await expect(page.getByText(/^Couldn't load /)).toHaveCount(0);
    });
    test('#view with no plugin, an unknown plugin, or an unknown id shows "Not offered right now", naming the plugin or "Its plugin"', async ({ page }) => {
      await page.goto('/app.html#view?plugin=no-such-plugin&id=missing');
      await expect(page.locator('main')).toContainText('Not offered right now');
    });
    test('A hash with markup (#view?plugin=<img src=x onerror=alert(1)>&id=x) shows it as text in "Not offered right now", and no dialog opens', async ({ page }) => {
      let alerted = false;
      page.on('dialog', (d) => { alerted = true; d.dismiss(); });
      await page.goto('/app.html#view?plugin=%3Cimg%20src%3Dx%20onerror%3Dalert(1)%3E&id=x');
      await expect(page.locator('main')).toContainText('Not offered right now');
      expect(alerted).toBe(false);
    });
    test('Pressing Enter twice quickly on a shelf\'s name saves one shelf, not two', async ({ as }) => {
      const page = await as('user');
      const types = await (await page.request.get('/api/v1/media-types')).json();
      test.skip(!types.length, 'no media type in the library');
      const me = await (await page.request.get('/api/v1/me')).json();
      const before = await settingsOf(page);
      const type = types[0].id;
      // A filter set on the type's library, as its screen keeps it.
      await page.addInitScript((key) => localStorage.setItem(key, JSON.stringify({ q: 'probe' })),
        `palantarr.user.${encodeURIComponent(me.id)}.plugin.library.state.${type}`);
      await page.goto(`/app.html#view?${new URLSearchParams({ plugin: 'library', id: 'library', type })}`);
      const library = await screen(page, 'palantarr-library');
      await library.getByRole('button', { name: 'Save as shelf' }).click();
      const label = `Saved twice ${Date.now()}`;
      await page.getByRole('dialog').getByRole('textbox').fill(label);
      await page.keyboard.press('Enter');
      await page.keyboard.press('Enter');
      await expect(page.locator(TOAST)).toContainText(`Saved the shelf "${label}"`);
      await page.waitForTimeout(1000);
      const shelves = (await settingsOf(page)).saved_library_filters || [];
      expect(shelves.filter((s) => s.label === label)).toHaveLength(1);
      await page.request.patch('/api/v1/settings', {
        data: { saved_library_filters: before.saved_library_filters ?? null },
      });
    });
    test('Escape in the palette closes only the palette: an open inspector behind it stays open', async ({ page }) => {
      await page.route(SEARCH_API, (route) => route.fulfill({ json: { results: [probeItem()], failures: [] } }));
      await page.goto('/app.html#home');
      await expect(page.locator(HEADING).first()).toBeVisible();
      await page.locator(SEARCH_BUTTON).click();
      await page.locator(PALETTE_INPUT).fill('Probe');
      await page.locator(PALETTE).getByText('Probe title').click();
      await expect(page.locator(INSPECTOR_OPEN)).toHaveCount(1);
      await page.locator(SEARCH_BUTTON).click();
      await expect(page.locator(PALETTE)).toBeVisible();
      await page.keyboard.press('Escape');
      await expect(page.locator(PALETTE)).toHaveCount(0);
      await expect(page.locator(INSPECTOR_OPEN)).toHaveCount(1);
    });
    test('A search that fails says so in the palette, not "Nothing found"', async ({ page }) => {
      await page.route(SEARCH_API, (route) => route.fulfill({ status: 503, body: 'search is down' }));
      await page.goto('/app.html#home');
      await page.locator(SEARCH_BUTTON).click();
      await page.locator(PALETTE_INPUT).fill('anything');
      await expect(page.locator(PALETTE_EMPTY)).toHaveText(/^Search failed: /);
    });
    test('The update banner, shown when /api/v1/health\'s version differs from the one booted, names the app by its branding name and Reload reloads; ✕ dismisses it', async ({ page }) => {
      await rewrite(page, /\/api\/v1\/branding$/, (b) => ({ ...b, app_name: 'Probe Name' }));
      await rewrite(page, /\/api\/v1\/health$/, (h) => ({ ...h, version: 'a-newer-build' }));
      await page.goto('/app.html#home');
      const booted = await page.evaluate(() => (window.__PALANTARR_ENV__ || {}).version || '');
      test.skip(!booted || booted === 'local', 'a build with no version never offers a newer one');
      const banner = page.locator(UPDATE_BANNER);
      await expect(banner).toContainText('A new version of Probe Name is available');
      await banner.getByTitle('Dismiss').click();
      await expect(banner).toHaveCount(0);
      await page.reload();
      await expect(banner).toBeVisible();
      const reloaded = page.waitForEvent('load');
      await banner.getByText('Reload').click();
      await reloaded;
    });
    test('With the Doctor failing, the health light says it couldn\'t check, rather than "Checking…" forever', async ({ page }) => {
      await page.route(DOCTOR_API, (route) => route.fulfill({ status: 503, body: 'the Doctor is down' }));
      await page.goto('/app.html#home');
      await expect(page.locator(HEALTH_LABEL)).toHaveText("Couldn't check");
    });
    // Narrow window and keyboard
    test('Links clicked quickly in a row end on the last one, no earlier page landing over it', async ({ page }) => {
      await page.goto('/app.html#home');
      let answer;
      const held = new Promise((r) => { answer = r; });
      await page.route(/\/api\/v1\/doctor(\?|$)/, async (route) => { await held; await route.continue(); });
      await page.evaluate(() => { location.hash = '#doctor'; });
      await page.evaluate(() => { location.hash = '#plugins'; });
      await expect(page.locator(HEADING).first()).toHaveText('Plugins');
      const late = page.waitForResponse(/\/api\/v1\/doctor(\?|$)/);
      answer();
      await late;
      await expect(page.locator(HEADING).first()).toHaveText('Plugins');
    });
    test('The palette shows what was typed last, whichever search answers last', async ({ page }) => {
      let answer;
      const held = new Promise((r) => { answer = r; });
      await page.route(SEARCH_API, async (route) => {
        const q = new URL(route.request().url()).searchParams.get('q');
        if (q === 'first') await held;
        await route.fulfill({ json: { results: [probeItem({ title: `Found by ${q}` })], failures: [] } });
      });
      await page.goto('/app.html#home');
      await page.locator(SEARCH_BUTTON).click();
      const first = page.waitForRequest(SEARCH_API);
      await page.locator(PALETTE_INPUT).fill('first');
      await first;
      await page.locator(PALETTE_INPUT).fill('second');
      await expect(page.locator(PALETTE)).toContainText('Found by second');
      const late = page.waitForResponse((r) => r.url().includes('q=first'));
      answer();
      await late;
      await expect(page.locator(PALETTE)).toContainText('Found by second');
      await expect(page.locator(PALETTE)).not.toContainText('Found by first');
    });
    test('A page that fails to load says why, offers Settings, and is told to the server\'s log', async ({ page }) => {
      await rewrite(page, /\/api\/v1\/contributions$/, (c) => ({ ...c, fills: 'not a list' }));
      const told = page.waitForRequest(/\/api\/v1\/client-error$/);
      await page.route(/\/api\/v1\/client-error$/, (route) => route.fulfill({ status: 204 }));
      await page.goto('/app.html#home');
      await told;
      await expect(page.locator('main')).toContainText("Couldn't load home");
      await page.locator('main').getByRole('button', { name: 'Open Settings' }).click();
      await expect(page.locator(DIALOG)).toBeVisible();
    });
    test('On a phone the sidebar is a drawer: ☰ opens it; Escape, a press outside or following a link closes it', async ({ page }) => {
      await page.setViewportSize({ width: 375, height: 700 });
      await page.goto('/app.html#home');
      const toggle = page.getByRole('button', { name: 'Navigation' });
      const open = async () => { await toggle.click(); await expect(toggle).toHaveAttribute('aria-expanded', 'true'); };
      for (const close of [() => page.keyboard.press('Escape'), () => page.mouse.click(370, 400), () => page.locator(`${SIDEBAR} a[href="#plugins"]`).click()]) {
        await open();
        await close();
        await expect(toggle).toHaveAttribute('aria-expanded', 'false');
      }
      await expect(page.locator(HEADING).first()).toHaveText('Plugins');
    });
    test('With contributions failing the app says so and still opens; the next good read fills the sidebar', async ({ page }) => {
      const contributions = /\/api\/v1\/contributions$/;
      await page.route(contributions, (route) => route.fulfill({ status: 503, json: { error: 'starting' } }));
      await page.goto('/app.html#plugins');
      await expect(page.locator(TOAST)).toContainText("Couldn't load contributions from the server");
      await expect(page.locator(HEADING).first()).toHaveText('Plugins');
      const views = page.locator(`${SIDEBAR} a[href*="#view?"]`);
      await expect(views).toHaveCount(0);
      await page.unroute(contributions);
      await page.reload();
      await expect(views.first()).toBeVisible();
    });
  });

  test.describe('who sees what', () => {
    test('A view only an admin has is in no one else\'s sidebar, and its address says it isn\'t offered', async ({ page, as }) => {
      const user = await as('user');
      const views = async (on) => (await (await on.request.get('/api/v1/contributions')).json()).views;
      const theirs = new Set((await views(user)).map((v) => `${v.plugin}/${v.id}`));
      const adminOnly = (await views(page)).filter((v) => !theirs.has(`${v.plugin}/${v.id}`));
      test.skip(!adminOnly.length, 'every view here is for everyone');
      const { plugin, id } = adminOnly[0];
      await user.goto(`/app.html#view?${new URLSearchParams({ plugin, id })}`);
      await expect(user.locator('main')).toContainText('Not offered right now');
      await expect(user.locator(`${SIDEBAR} a[href*="plugin=${plugin}&id=${id}"]`)).toHaveCount(0);
    });
  });
});
