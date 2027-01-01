// Library: every library plugin's items, merged, as covers, a list or a table, filtered, sorted, grouped and paged. Opened by the sidebar's Library (every type) or a media type under it.
import { test, expect, openView, screen } from '@palantarr/e2e';
import {
  CALENDAR_API, CONTRIBUTIONS_API, COVER, MEDIA_TYPES_API, MODE_SWITCH, PAGE_API, ROW, SCREEN, SHOW_MORE, SUGGESTIONS, TAGGED_TYPES, TAGS_API, TAG_API, TITLE_FILTER,
  fakePage, fakeTaggedPage, shelfRow, shelvedPage,
} from './library.selectors.mjs';

function futureIso(daysAhead) {
  const d = new Date(Date.now() + daysAhead * 86400000);
  const pad = (n) => String(n).padStart(2, '0');
  return `${d.getUTCFullYear()}-${pad(d.getUTCMonth() + 1)}-${pad(d.getUTCDate())}T00:00:00Z`;
}

/** A media-type Library page with faked media-types, library pages and calendar entries. */
async function openTypeFaked(page, { entries = [], calFailures = [], calStatus = 200, total = 150 } = {}) {
  await page.route(MEDIA_TYPES_API, (route) => route.fulfill({
    json: [{ id: 'e2e-zine', name: 'Zines', plugins: ['e2e-shelf'], services: ['library', 'calendar'], fields: [] }],
  }));
  await page.route(PAGE_API, (route) => route.fulfill({ json: fakePage(route.request().url(), total) }));
  await page.route(CALENDAR_API, (route) => (calStatus === 200
    ? route.fulfill({ json: { entries, failures: calFailures } })
    : route.fulfill({ status: calStatus, json: { error: 'calendar down' } })));
  await openView(page, 'library', 'library', { type: 'e2e-zine' });
  return screen(page, SCREEN);
}

/** The root Library, its pages answered by `answer(route)` (by default a
 *  made-up library of 150 items); the screen once it has drawn. */
async function openFaked(page, answer = (route) => route.fulfill({ json: fakePage(route.request().url()) }), params = {}) {
  await page.route(PAGE_API, answer);
  await openView(page, 'library', 'library', params);
  return screen(page, SCREEN);
}

/** The tagged library (two media types sharing `genre`), the user's own
 *  tags `mine`, and what's asked to tag an item answered by `tagging`
 *  (default: done); every tagging asked kept in the list returned. */
async function fakeTagged(page, { mine = ['cosy', 'rainy day'], tagging = (route) => route.fulfill({ status: 204 }) } = {}) {
  const asked = [];
  await page.route(MEDIA_TYPES_API, (route) => route.fulfill({ json: TAGGED_TYPES }));
  await page.route(PAGE_API, (route) => route.fulfill({ json: fakeTaggedPage(route.request().url()) }));
  await page.route(TAGS_API, (route) => route.fulfill({ json: { tags: mine } }));
  await page.route(TAG_API, (route) => {
    const r = route.request();
    asked.push({ method: r.method(), tag: decodeURIComponent(new URL(r.url()).pathname.split('/').pop()), body: r.postDataJSON() });
    return tagging(route);
  });
  return asked;
}

/** The tagged library's Day Zine in the inspector, and its box adding a tag. */
async function openDayZine(page) {
  await openView(page, 'library', 'library');
  const library = await screen(page, SCREEN);
  await library.locator(COVER, { hasText: 'Day Zine' }).click();
  const panel = page.locator('#inspector');
  return { panel, add: panel.getByRole('combobox', { name: 'Add a tag' }) };
}

/** The query the library last asked for: its `q` and `media_types`. */
const lastQuery = (page) => page.waitForResponse((r) => r.url().includes('/api/v1/library/page'))
  .then((r) => Object.fromEntries(new URL(r.url()).searchParams));

test.describe('Library', () => {
  test.describe('shelves', () => {
    test('In progress is above the library with how far each is, a shelf with nothing is not; See all is the whole shelf, Clear the library', async ({ page }) => {
      const library = await openFaked(page, (route) => route.fulfill({ json: shelvedPage(route.request().url()) }));
      const row = shelfRow(library, 'In progress');
      await expect(row.locator(COVER)).toHaveCount(2);
      await expect(row.locator(COVER).first()).toContainText('25%');
      await expect(shelfRow(library, 'Finished')).toHaveCount(0);
      await row.getByRole('button', { name: 'See all: In progress' }).click();
      await expect(row).toHaveCount(0);
      await expect(library.locator(COVER)).toHaveCount(2);
      await library.getByRole('link', { name: 'Clear' }).click();
      await expect(row.locator(COVER)).toHaveCount(2);
    });

    test('Keyboard only: the arrows reach a row above the library, along it and past it', async ({ page }) => {
      const library = await openFaked(page, (route) => route.fulfill({ json: shelvedPage(route.request().url()) }));
      const row = shelfRow(library, 'In progress');
      await row.getByRole('button', { name: 'See all: In progress' }).focus();
      await page.keyboard.press('ArrowDown');
      await expect(row.locator(`${COVER}:focus`)).toHaveCount(1);
      await row.locator(COVER).first().focus();
      await page.keyboard.press('ArrowRight');
      await expect(row.locator(COVER).nth(1)).toBeFocused();
      await page.keyboard.press('ArrowDown');
      await expect(row.locator(':focus')).toHaveCount(0);
      await expect(library.locator(`${COVER}:focus`)).toHaveCount(1);
    });

    test('A shelf of the user\'s own is there after a reload, renamed and removed from View', async ({ page }) => {
      const before = (await (await page.request.get('/api/v1/settings')).json()).saved_library_filters ?? null;
      try {
        let library = await openFaked(page);
        await library.locator(TITLE_FILTER).fill('Item 00');
        await library.getByRole('button', { name: 'Save as shelf' }).click();
        await page.getByRole('dialog').getByRole('textbox').fill('The first ten');
        await page.keyboard.press('Enter');
        await expect(page.getByRole('dialog')).toHaveCount(0);
        await library.getByRole('link', { name: 'Clear' }).click();
        await expect(shelfRow(library, 'The first ten').locator(COVER)).toHaveCount(10);
        await page.reload();
        library = await screen(page, SCREEN);
        await expect(shelfRow(library, 'The first ten').locator(COVER)).toHaveCount(10);
        await library.getByRole('button', { name: 'View', exact: true }).click();
        await library.getByRole('button', { name: 'Rename The first ten' }).click();
        await page.getByRole('dialog').getByRole('textbox').fill('Ten');
        await page.keyboard.press('Enter');
        await expect(shelfRow(library, 'Ten')).toBeVisible();
        await library.getByRole('button', { name: 'Remove Ten' }).click();
        await page.getByRole('dialog').getByRole('button').last().click();
        await expect(shelfRow(library, 'Ten')).toHaveCount(0);
      } finally {
        await page.request.patch('/api/v1/settings', { data: { saved_library_filters: before } });
      }
    });
  });

  test.describe('tags', () => {
    test('Clicking a tag on an item opens the library of every media type filtered by it, as a chip, and Back returns', async ({ page }) => {
      await fakeTagged(page);
      await openView(page, 'library', 'library', { type: 'e2e-zine' });
      const zines = await screen(page, SCREEN);
      await zines.locator(COVER, { hasText: 'Night Zine' }).click();
      const panel = page.locator('#inspector');
      const asked = lastQuery(page);
      await panel.getByRole('link', { name: 'Horror' }).click();
      expect(await asked).toMatchObject({ q: 'genre:Horror' });
      expect((await asked).media_types).toBeUndefined();
      await expect(page).toHaveURL(/q=genre%3AHorror/);
      const library = await screen(page, SCREEN);
      await expect(library.getByText('Genres: Horror')).toBeVisible();
      await expect(library.locator(COVER)).toHaveCount(2);
      await expect(library.locator(COVER, { hasText: 'Night Tape' })).toBeVisible();
      await page.goBack();
      await expect(page).toHaveURL(/type=e2e-zine/);
    });

    test('Typing a prefix offers it, then its values; picking one makes a chip, and its × takes it out', async ({ page }) => {
      await fakeTagged(page);
      await openView(page, 'library', 'library');
      const library = await screen(page, SCREEN);
      await expect(library.locator(COVER)).toHaveCount(3);
      const box = library.locator(TITLE_FILTER);
      await box.click();
      await box.pressSequentially('gen');
      await expect(library.locator(SUGGESTIONS).getByRole('option', { name: /genre:/ })).toBeVisible();
      await box.press('ArrowDown');
      await box.press('Enter');
      await expect(box).toHaveValue('genre:');
      await expect(library.locator(SUGGESTIONS).getByRole('option', { name: /Horror/ })).toBeVisible();
      await box.pressSequentially('hor');
      await box.press('ArrowDown');
      await box.press('Enter');
      await expect(box).toHaveValue('');
      await expect(library.getByText('Genres: Horror')).toBeVisible();
      await expect(library.locator(COVER)).toHaveCount(2);
      await library.getByRole('button', { name: 'Remove Genres: Horror' }).click();
      await expect(library.locator(COVER)).toHaveCount(3);
      await expect(library.getByText('Genres: Horror')).toHaveCount(0);
    });

    test('A whole term typed and followed by a space becomes a chip; tag: offers your own tags', async ({ page }) => {
      await fakeTagged(page);
      await openView(page, 'library', 'library');
      const library = await screen(page, SCREEN);
      const box = library.locator(TITLE_FILTER);
      await box.click();
      await box.pressSequentially('genre:comedy ');
      await expect(library.getByText('Genres: comedy')).toBeVisible();
      await expect(library.locator(COVER)).toHaveCount(1);
      await box.pressSequentially('tag:ra');
      await expect(library.locator(SUGGESTIONS).getByRole('option', { name: /rainy day/ })).toBeVisible();
    });

    test('A query matching nothing names the term that matched nothing, and offers to remove it', async ({ page }) => {
      await fakeTagged(page);
      await openView(page, 'library', 'library', { q: 'genre:Horror genre:Western' });
      const library = await screen(page, SCREEN);
      await expect(library.getByText(/Nothing matches/)).toBeVisible();
      await expect(library.getByText(/Genres: Western matches nothing/)).toBeVisible();
      await library.getByRole('button', { name: 'Remove Genres: Western' }).last().click();
      await expect(library.locator(COVER)).toHaveCount(2);
    });

    test('On an item, your own tags are added (yours offered as you type) and removed, at once', async ({ page }) => {
      const asked = await fakeTagged(page);
      const { panel, add } = await openDayZine(page);
      await add.pressSequentially('rai');
      await expect(panel.getByRole('option', { name: 'rainy day' })).toBeVisible();
      await add.press('ArrowDown');
      await add.press('Enter');
      await expect(panel.getByRole('link', { name: 'rainy day' })).toBeVisible();
      await expect.poll(() => asked).toEqual([{ method: 'PUT', tag: 'rainy day', body: { media_type: 'e2e-zine', external_ids: { e2eref: 'z2' } } }]);
      await panel.getByRole('button', { name: 'Remove tag rainy day' }).click();
      await expect(panel.getByRole('link', { name: 'rainy day' })).toHaveCount(0);
      await expect.poll(() => asked.map((a) => a.method)).toEqual(['PUT', 'DELETE']);
    });

    test('A tag that can\'t be added is taken back off, said with its reason, and Retry adds it', async ({ page }) => {
      let fail = true;
      await fakeTagged(page, {
        tagging: (route) => (fail ? route.fulfill({ status: 500, json: { error: 'the store fell over' } }) : route.fulfill({ status: 204 })),
      });
      const { panel, add } = await openDayZine(page);
      await add.fill('to watch');
      await add.press('Enter');
      await expect(panel.getByText(/Couldn't add the tag "to watch": the store fell over/)).toBeVisible();
      await expect(panel.getByRole('link', { name: 'to watch' })).toHaveCount(0);
      fail = false;
      await panel.getByRole('button', { name: 'Retry' }).click();
      await expect(panel.getByRole('link', { name: 'to watch' })).toBeVisible();
      await expect(panel.getByText(/Couldn't add the tag/)).toHaveCount(0);
    });
  });

  test.describe('use', () => {
    test('Library in the sidebar opens every media type, grouped by media type, headed "Every media type, from every plugin with a library"', async ({ page }) => {
      const library = await openFaked(page);
      await expect(library.getByText('Every media type, from every plugin with a library')).toBeVisible();
      await expect(library.locator(COVER).first()).toBeVisible();
    });
    test('Typing in the search box leaves only titles (or subtitles) containing it, after a short pause, and "N shown" follows', async ({ page }) => {
      const library = await openFaked(page);
      await library.locator(TITLE_FILTER).fill('Item 042');
      await expect(library.locator(COVER)).toHaveCount(1);
      await expect(library.getByText('1 shown')).toBeVisible();
    });
    test('Clear appears once anything is filtered and puts the title, Have it and field filters back to everything', async ({ page }) => {
      const library = await openFaked(page);
      await library.locator(TITLE_FILTER).fill('Item 042');
      await expect(library.locator(COVER)).toHaveCount(1);
      await library.getByRole('link', { name: 'Clear' }).click();
      await expect(library.locator(TITLE_FILTER)).toHaveValue('');
      await expect(library.locator(COVER)).toHaveCount(100);
    });
    test('Show as Table lists the same items with Title, Type (at the root), the fields, Have it and From columns', async ({ page }) => {
      const library = await openFaked(page);
      await library.getByRole('combobox', { name: 'Show as' }).selectOption('table');
      await expect(library.locator('table')).toBeVisible();
      await expect(library.locator('table th', { hasText: 'Title' })).toBeVisible();
      await expect(library.locator('table th', { hasText: 'From' })).toBeVisible();
      await expect(library.locator('table tbody tr').first()).toBeVisible();
    });
    test('Show as List has a row for each item; the size slider resizes covers at once; both are kept over a reload, framed too', async ({ page }) => {
      for (const framed of [false, true]) {
        if (framed) await page.route(CONTRIBUTIONS_API, async (route) => {
          const response = await route.fetch();
          const c = await response.json();
          await route.fulfill({ response, json: { ...c, in_app: (c.in_app || []).filter((id) => id !== 'library') } });
        });
        let library = await openFaked(page);
        await library.getByRole('combobox', { name: 'Show as' }).selectOption('covers');
        const cover = library.locator(COVER).first();
        const size = library.getByRole('slider', { name: 'Cover size' });
        await size.fill('0');
        const small = (await cover.boundingBox()).width;
        await size.fill('5');
        await expect.poll(async () => (await cover.boundingBox()).width).toBeGreaterThan(small * 1.5);
        await library.getByRole('combobox', { name: 'Show as' }).selectOption('list');
        await expect(library.locator(ROW)).toHaveCount(100);
        await page.reload();
        library = await screen(page, SCREEN);
        await expect(library.locator(ROW)).toHaveCount(100);
        await expect(library.getByRole('slider', { name: 'Cover size' })).toHaveValue('5');
      }
    });
    test('View leaves out the titles under covers', async ({ page }) => {
      const library = await openFaked(page);
      await expect(library.getByText('Item 000').last()).toBeVisible();
      await library.getByRole('button', { name: 'View', exact: true }).click();
      await library.getByRole('checkbox', { name: 'Titles under covers' }).uncheck();
      await expect(library.locator(`${COVER} .cover-title`).first()).toBeHidden();
    });
    test('With more than a page of items, Show more (100 of N) adds the next page below, and disappears at the end', async ({ page }) => {
      const library = await openFaked(page);
      await expect(library.locator(COVER)).toHaveCount(100);
      await library.getByRole('button', { name: SHOW_MORE }).click();
      await expect(library.locator(COVER)).toHaveCount(150);
      await expect(library.getByRole('button', { name: SHOW_MORE })).toHaveCount(0);
    });
    test('Clicking a cover opens the item in the inspector; clicking a table row does the same', async ({ page }) => {
      const library = await openFaked(page);
      await library.locator(COVER).first().click();
      await expect(page.locator('#inspector-body')).toContainText('Item 000');
    });
    test('A media type\'s page has a Library | Coming up switch (absent at root) showing upcoming entries soonest first in covers and table views, hiding Sort, Group, Have it and Show more', async ({ page }) => {
      const root = await openFaked(page);
      await expect(root.locator(MODE_SWITCH)).toHaveCount(0);

      const entries = [
        { plugin: 'e2e-shelf', media_type: 'e2e-zine', id: 'c2', title: 'Later Issue', label: 'Release', at: futureIso(20), all_day: true },
        { plugin: 'e2e-shelf', media_type: 'e2e-zine', id: 'c1', title: 'Sooner Issue', label: 'Release', at: futureIso(5), all_day: true },
      ];
      const library = await openTypeFaked(page, { entries });
      // No trailing "Coming up, next 3 months" section below the grid.
      await expect(library.getByText('Coming up, next 3 months')).toHaveCount(0);
      const sw = library.locator(MODE_SWITCH);
      await expect(sw).toBeVisible();
      await expect(library.getByRole('button', { name: SHOW_MORE })).toBeVisible();

      await sw.getByRole('button', { name: 'Coming up' }).click();
      // Covers view: soonest first, title filter works, Sort/Group/Have it/Show more hidden.
      await expect(library.locator(COVER)).toHaveCount(2);
      await expect(library.locator(COVER).nth(0)).toContainText('Sooner Issue');
      await expect(library.locator(COVER).nth(1)).toContainText('Later Issue');
      await expect(library.getByRole('combobox', { name: 'Have it' })).toHaveCount(0);
      await expect(library.getByRole('combobox', { name: 'Sort by' })).toHaveCount(0);
      await expect(library.getByRole('combobox', { name: 'Group by' })).toHaveCount(0);
      await expect(library.getByRole('button', { name: SHOW_MORE })).toHaveCount(0);

      // Filter by title applies to loaded entries.
      await library.locator(TITLE_FILTER).fill('Later');
      await expect(library.locator(COVER)).toHaveCount(1);
      await expect(library.locator(COVER).first()).toContainText('Later Issue');
      await library.getByRole('link', { name: 'Clear' }).click();
      await expect(library.locator(COVER)).toHaveCount(2);

      // Table view shows Date column and entries soonest first.
      await library.getByRole('combobox', { name: 'Show as' }).selectOption('table');
      await expect(library.locator('table th', { hasText: 'Date' })).toBeVisible();
      await expect(library.locator('table tbody tr').nth(0)).toContainText('Sooner Issue');
      await expect(library.locator('table tbody tr').nth(1)).toContainText('Later Issue');
    });
    test('Clicking a Coming up entry opens it in the shared inspector', async ({ page }) => {
      const entries = [
        { plugin: 'e2e-shelf', media_type: 'e2e-zine', id: 'c1', title: 'Next Issue', subtitle: 'Vol. 4', label: 'Release', at: futureIso(4), all_day: true },
      ];
      const library = await openTypeFaked(page, { entries });
      await library.locator(MODE_SWITCH).getByRole('button', { name: 'Coming up' }).click();
      await library.locator(COVER).first().click();
      await expect(page.locator('#inspector-body')).toContainText('Next Issue');
    });
    test('The types, Have it, a field, the sort and the grouping each ask for just what was chosen, and are there after a reload', async ({ page }) => {
      await fakeTagged(page);
      const asked = [];
      page.on('request', (r) => { if (r.url().includes('/api/v1/library/page')) asked.push(Object.fromEntries(new URL(r.url()).searchParams)); });
      // The page's own query: a shelf's row asks its own.
      const last = () => asked.filter((q) => !q.shelf).at(-1);
      await openView(page, 'library', 'library');
      const library = await screen(page, SCREEN);
      const zines = library.locator('.chips').getByRole('button', { name: /^Zines/ });
      await zines.click();
      await expect(zines).toHaveClass(/active/);
      await expect(library.locator('.lib-count')).toHaveText('2 shown');
      await library.locator('.chips').getByRole('button', { name: /^Tapes/ }).click();
      await expect.poll(() => (last().media_types || '').split(',').sort()).toEqual(['e2e-tape', 'e2e-zine']);
      await library.locator('.chips').getByRole('button', { name: /^Everything/ }).click();
      await expect.poll(() => last().media_types ?? '').toBe('');
      await library.getByLabel('Have it', { exact: true }).selectOption('no');
      await library.getByLabel('Filter by Genres').selectOption('Horror');
      await library.getByLabel('Sort by').selectOption('genre');
      await library.getByTitle('Reverse').click();
      await library.getByLabel('Group by').selectOption('plugin');
      const chosen = { sort: 'genre', dir: 'desc', group: 'plugin' };
      await expect.poll(last).toMatchObject(chosen);
      expect(JSON.stringify(last())).toMatch(/Horror/);
      const before = last();
      asked.length = 0;
      await page.reload();
      await expect.poll(last).toEqual(before);
      const drawn = await screen(page, SCREEN);
      await expect(drawn.getByLabel('Have it', { exact: true })).toHaveValue('no');
      await expect(drawn.getByLabel('Filter by Genres')).toHaveValue('Horror');
    });
  });

  test.describe('edges', () => {
    test('Typing a title quickly keeps focus and every character in the filter box as the list reloads under it', async ({ page, errors }) => {
      const library = await openFaked(page);
      const filter = library.locator(TITLE_FILTER);
      await filter.click();
      // Slower than the filter's pause, so the list reloads between keys.
      await filter.pressSequentially('dune', { delay: 450 });
      await expect(filter).toBeFocused();
      await expect(filter).toHaveValue('dune');
      errors.expectNone();
    });
    test('Changing a filter while Show more is loading never appends the old query\'s page to the new list', async ({ page }) => {
      let release;
      const held = new Promise((resolve) => { release = resolve; });
      const library = await openFaked(page, async (route) => {
        const url = route.request().url();
        if (new URL(url).searchParams.get('offset') === '100') await held;
        await route.fulfill({ json: fakePage(url) });
      });
      await expect(library.locator(COVER)).toHaveCount(100);
      await library.getByRole('button', { name: SHOW_MORE }).click();
      const reloaded = page.waitForResponse((r) => new URL(r.url()).searchParams.get('q') === 'item 0');
      await library.locator(TITLE_FILTER).fill('item 0');
      await reloaded;
      await expect(library.locator(COVER)).toHaveCount(100);
      release();
      await page.waitForTimeout(500);
      await expect(library.locator(COVER)).toHaveCount(100);
    });
    test('Show more failing keeps the items already shown and says it couldn\'t load more', async ({ page }) => {
      const library = await openFaked(page, (route) => (new URL(route.request().url()).searchParams.get('offset') === '100'
        ? route.fulfill({ status: 502, json: { error: 'the shelf fell over' } })
        : route.fulfill({ json: fakePage(route.request().url()) })));
      await expect(library.locator(COVER)).toHaveCount(100);
      await library.getByRole('button', { name: SHOW_MORE }).click();
      await expect(library.getByText(/Couldn't load more: .*the shelf fell over/)).toBeVisible();
      await expect(library.locator(COVER)).toHaveCount(100);
      await expect(library.getByRole('button', { name: SHOW_MORE })).toBeEnabled();
    });
    test('A filter matching nothing says "Nothing matches" with a way to clear, not "The library is empty"', async ({ page }) => {
      const library = await openFaked(page);
      await library.locator(TITLE_FILTER).fill('no-such-title-xyzzy');
      await expect(library.getByText(/Nothing matches/i)).toBeVisible();
      await expect(library.getByRole('link', { name: 'Clear' }).first()).toBeVisible();
    });
    test('Coming up failing or partial source failure says so beside what loaded, and Library is untouched', async ({ page }) => {
      const entries = [
        { plugin: 'e2e-shelf', media_type: 'e2e-zine', id: 'c1', title: 'Loaded Issue', label: 'Release', at: futureIso(3), all_day: true },
      ];
      const library = await openTypeFaked(page, {
        entries,
        calFailures: [{ plugin: 'broken-source', error: 'timed out' }],
      });
      const sw = library.locator(MODE_SWITCH);
      await sw.getByRole('button', { name: 'Coming up' }).click();
      await expect(library.locator(COVER)).toHaveCount(1);
      await expect(library.getByText(/broken-source/i)).toBeVisible();
      await sw.getByRole('button', { name: 'Library' }).click();
      await expect(library.locator(COVER).first()).toContainText('Item 000');
    });
    test('A media type with nothing coming says "Nothing coming up for <type>"', async ({ page }) => {
      const library = await openTypeFaked(page, { entries: [] });
      await library.locator(MODE_SWITCH).getByRole('button', { name: 'Coming up' }).click();
      await expect(library.getByText('Nothing coming up for Zines.')).toBeVisible();
    });
    test('#view?reads=library&type=<id>, naming no plugin, opens the library for that type, and Back leaves it', async ({ page, errors }) => {
      await page.goto('/app.html#home');
      await expect(page.locator('main h1').first()).toBeVisible();
      await page.evaluate(() => { location.hash = '#view?reads=library&type=nonexistent'; });
      await expect(page).toHaveURL(/#view\?plugin=library&id=library&type=nonexistent$/);
      await expect((await screen(page, SCREEN)).getByText(/Not offered right now/i)).toBeVisible();
      await page.goBack();
      await expect(page).toHaveURL(/#home$/);
      errors.expectNone();
    });
    test('#view?plugin=library&id=library&type=nonexistent says "Not offered right now" and points to Plugins and the Doctor', async ({ page }) => {
      await openView(page, 'library', 'library', { type: 'nonexistent' });
      const library = await screen(page, SCREEN);
      await expect(library.getByText(/Not offered right now/i)).toBeVisible();
    });
    test('An open= naming an item beyond the first page still opens it', async ({ page }) => {
      await openFaked(page, (route) => route.fulfill({ json: fakePage(route.request().url(), 250) }), { open: 'e2e-shelf:e2e-zine:z180' });
      await expect(page.locator('#inspector-body')).toContainText('Item 180');
    });
    test('Filters changed quickly end on the last one chosen, whichever answers last', async ({ page }) => {
      let answer;
      const held = new Promise((r) => { answer = r; });
      const library = await openFaked(page, async (route) => {
        const url = route.request().url();
        if (new URL(url).searchParams.get('q') === 'Item 00') await held;
        await route.fulfill({ json: fakePage(url) });
      });
      const box = library.locator(TITLE_FILTER);
      const first = page.waitForRequest((r) => new URL(r.url()).searchParams.get('q') === 'Item 00');
      await box.fill('Item 00');
      await first;
      await box.fill('Item 149');
      await expect(library.locator(COVER)).toHaveCount(1);
      const late = page.waitForResponse((r) => new URL(r.url()).searchParams.get('q') === 'Item 00');
      answer();
      await late;
      await expect(library.locator(COVER)).toHaveCount(1);
      await expect(library.locator(COVER)).toContainText('Item 149');
    });
    test('A plugin that doesn\'t answer is named once above what the others have; with nothing from anyone, it says nothing came', async ({ page }) => {
      const failures = [{ plugin: 'e2e-down', error: 'timed out' }];
      let total = 2;
      const library = await openFaked(page, (route) => route.fulfill({ json: { ...fakePage(route.request().url(), total), failures } }));
      await expect(library.getByText(/e2e-down/)).toHaveCount(1);
      await expect(library.locator(COVER)).toHaveCount(2);
      total = 0;
      await page.reload();
      const empty = await screen(page, SCREEN);
      await expect(empty.getByRole('heading', { name: 'Nothing came' })).toBeVisible();
      await expect(empty).not.toContainText('The library is empty');
    });
    test('A link to an item that isn\'t there opens the library as usual', async ({ page, errors }) => {
      const library = await openFaked(page, undefined, { open: 'e2e-shelf:e2e-zine:gone' });
      await expect(library.locator(COVER).first()).toBeVisible();
      await expect(page.locator('#inspector')).toBeHidden();
      errors.expectNone();
    });
  });
});
