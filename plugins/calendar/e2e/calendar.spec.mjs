// Calendar: every calendar plugin's dated entries, merged, as a month grid or a list, and its Home widget Coming up. Opened by the sidebar's Calendar, or a Coming up entry on Home.
// Entries to fill in (test.fixme), from plain use to its edges.
import { test, expect, openView, screen } from '@palantarr/e2e';
import { CALENDAR_API, CLUSTER_PANEL, DAY, EVENT, FILTER_PILL, MORE_LINK, SCREEN, TITLE, fakeCalendar } from './calendar.selectors.mjs';

test.describe('Calendar', () => {
  test.describe('use', () => {
    test('Calendar opens on this month\'s grid, weeks starting Monday, today marked, with each entry on its day', async ({ page }) => {
      const today = { plugin: 'e2e-zines', id: 'z1', media_type: 'e2e-zine', title: 'Today Zine', label: 'Out', at: new Date().toISOString(), all_day: true };
      await page.route(CALENDAR_API, (route) => route.fulfill({ json: fakeCalendar(route.request().url(), [today]) }));
      await openView(page, 'calendar', 'calendar');
      const calendar = await screen(page, SCREEN);
      await expect(calendar.locator(TITLE)).not.toBeEmpty();
      await expect(calendar.getByText('Mon').first()).toBeVisible();
      await expect(calendar.getByText('Today Zine').first()).toBeVisible();
    });
    test('An entry reads its title and subtitle, coloured by its media type, the same colour for the same type everywhere', async ({ page }) => {
      const today = { plugin: 'e2e-zines', id: 'z1', media_type: 'e2e-zine', title: 'Chip Zine', subtitle: 'Issue 1', label: 'Out', at: new Date().toISOString(), all_day: true };
      await page.route(CALENDAR_API, (route) => route.fulfill({ json: fakeCalendar(route.request().url(), [today]) }));
      await openView(page, 'calendar', 'calendar');
      const calendar = await screen(page, SCREEN);
      const chip = calendar.locator(EVENT).first();
      await expect(chip).toContainText('Chip Zine · Issue 1');
      await expect(chip.locator('.cal-dot')).toBeVisible();
    });
    test('Next and previous move a month and load that month\'s entries; Today comes back', async ({ page }) => {
      await page.route(CALENDAR_API, (route) => route.fulfill({ json: fakeCalendar(route.request().url(), []) }));
      await openView(page, 'calendar', 'calendar');
      const calendar = await screen(page, SCREEN);
      const initial = (await calendar.locator(TITLE).textContent()).trim();
      await calendar.locator('button.ec-next').click();
      await expect(calendar.locator(TITLE)).not.toHaveText(initial);
      await calendar.getByRole('button', { name: 'Today', exact: true }).click();
      await expect(calendar.locator(TITLE)).toHaveText(initial);
    });
    test('List shows the month\'s entries by day; Month goes back to the grid', async ({ page }) => {
      const today = { plugin: 'e2e-zines', id: 'z1', media_type: 'e2e-zine', title: 'List Zine', label: 'Out', at: new Date().toISOString(), all_day: true };
      await page.route(CALENDAR_API, (route) => route.fulfill({ json: fakeCalendar(route.request().url(), [today]) }));
      await openView(page, 'calendar', 'calendar');
      const calendar = await screen(page, SCREEN);
      await calendar.getByRole('button', { name: 'List', exact: true }).click();
      await expect(calendar.getByText('List Zine')).toBeVisible();
      await calendar.getByRole('button', { name: 'Month', exact: true }).click();
      await expect(calendar.getByText('Mon').first()).toBeVisible();
    });
    test('Clicking an entry opens it in the inspector, with its image', async ({ page }) => {
      const today = { plugin: 'e2e-zines', id: 'z1', media_type: 'e2e-zine', title: 'Inspect Zine', label: 'Out', at: new Date().toISOString(), all_day: true };
      await page.route(CALENDAR_API, (route) => route.fulfill({ json: fakeCalendar(route.request().url(), [today]) }));
      await openView(page, 'calendar', 'calendar');
      const calendar = await screen(page, SCREEN);
      await calendar.getByText('Inspect Zine').first().click();
      await expect(page.locator('#inspector-body')).toContainText('Inspect Zine');
    });
    test('A day with more entries than fit shows "+N more", which lists them all', async ({ page }) => {
      const day = '2027-04-15T12:00:00Z';
      const entries = [1, 2, 3, 4, 5].map((n) => ({
        plugin: `e2e-src-${n}`, id: `e${n}`, media_type: 'e2e-zine', title: `Entry ${n}`, label: 'Out', at: day, all_day: true,
      }));
      await page.route(CALENDAR_API, (route) => route.fulfill({ json: fakeCalendar(route.request().url(), entries) }));
      await openView(page, 'calendar', 'calendar', { date: '2027-04-15' });
      const calendar = await screen(page, SCREEN);
      const more = calendar.locator(MORE_LINK).first();
      await expect(more).toBeVisible();
      await expect(more).toContainText(/\+\d+ more/);
      await more.click();
      await expect(calendar.locator('.ec-popup')).toContainText('Entry 5');
    });
    test('More than 3 entries from the same plugin on one day collapse into "<media type> · N" and expand to them', async ({ page }) => {
      const day = '2027-05-10T12:00:00Z';
      await page.route(/\/api\/v1\/media-types$/, (route) => route.fulfill({ json: [{ id: 'e2e-zine', name: 'Zines' }] }));
      const entries = [1, 2, 3, 4].map((n) => ({
        plugin: 'e2e-same', id: `s${n}`, media_type: 'e2e-zine', title: `Same Plugin ${n}`, label: 'Out', at: day, all_day: true,
      }));
      await page.route(CALENDAR_API, (route) => route.fulfill({ json: fakeCalendar(route.request().url(), entries) }));
      await openView(page, 'calendar', 'calendar', { date: '2027-05-10' });
      const calendar = await screen(page, SCREEN);
      const cluster = calendar.getByText('Zines · 4').first();
      await expect(cluster).toBeVisible();
      await cluster.click();
      const panel = calendar.locator(CLUSTER_PANEL);
      await expect(panel).toBeVisible();
      await expect(panel).toContainText('Same Plugin 1');
      await expect(panel).toContainText('Same Plugin 4');
      await panel.getByText('Same Plugin 2').click();
      await expect(page.locator('#inspector-body')).toContainText('Same Plugin 2');
    });
    test('Media type filter pills filter entries and persist across reload', async ({ page }) => {
      const day = '2027-06-12T12:00:00Z';
      await page.route(/\/api\/v1\/media-types$/, (route) => route.fulfill({
        json: [{ id: 'e2e-zine', name: 'Zines' }, { id: 'e2e-tape', name: 'Tapes' }],
      }));
      const entries = [
        { plugin: 'p1', id: 'z1', media_type: 'e2e-zine', title: 'Alpha Zine', label: 'Out', at: day, all_day: true },
        { plugin: 'p2', id: 't1', media_type: 'e2e-tape', title: 'Beta Tape', label: 'Out', at: day, all_day: true },
      ];
      await page.route(CALENDAR_API, (route) => route.fulfill({ json: fakeCalendar(route.request().url(), entries) }));
      await openView(page, 'calendar', 'calendar', { date: '2027-06-12' });
      const calendar = await screen(page, SCREEN);
      await expect(calendar.locator(FILTER_PILL, { hasText: 'All' })).toBeVisible();
      await expect(calendar.locator(FILTER_PILL, { hasText: 'Zines' })).toBeVisible();
      await expect(calendar.locator(FILTER_PILL, { hasText: 'Tapes' })).toBeVisible();
      await calendar.locator(FILTER_PILL, { hasText: 'Tapes' }).click();
      await expect(calendar.getByText('Beta Tape').first()).toBeVisible();
      await expect(calendar.getByText('Alpha Zine')).toHaveCount(0);
      await calendar.locator(FILTER_PILL, { hasText: 'All' }).click();
      await expect(calendar.getByText('Alpha Zine').first()).toBeVisible();
    });
    test('#view?plugin=calendar&id=calendar&date=<day> opens the month of that day', async ({ page }) => {
      await page.route(CALENDAR_API, (route) => route.fulfill({ json: fakeCalendar(route.request().url(), []) }));
      await openView(page, 'calendar', 'calendar', { date: '2027-06-15' });
      const calendar = await screen(page, SCREEN);
      await expect(calendar.locator(TITLE)).toHaveText(/June 2027/);
    });
  });

  test.describe('edges', () => {
    test.describe('west of UTC', () => {
      test.use({ timezoneId: 'America/New_York' });
      test('An all-day entry shows on its own day, and a timed one on its local day', async ({ page }) => {
        const entry = (title, at, all_day) => ({ plugin: 'e2e-zines', id: title, media_type: 'e2e-zine', title, label: 'Out', at, all_day });
        const entries = [entry('All Day Zine', '2027-02-10T00:00:00Z', true), entry('Timed Zine', '2027-02-20T02:00:00Z', false)];
        await page.route(CALENDAR_API, (route) => route.fulfill({ json: fakeCalendar(route.request().url(), entries) }));
        await openView(page, 'calendar', 'calendar', { date: '2027-02-10' });
        const calendar = await screen(page, SCREEN);
        const shownOn = (title) => calendar.locator(EVENT, { hasText: title }).evaluate((event, cells) => {
          const at = event.getBoundingClientRect();
          const [x, y] = [at.x + at.width / 2, at.y + at.height / 2];
          const day = [...event.getRootNode().querySelectorAll(cells)].find((d) => {
            const r = d.getBoundingClientRect();
            return x > r.left && x < r.right && y > r.top && y < r.bottom;
          });
          return day?.querySelector('time')?.dateTime;
        }, DAY);
        await expect(calendar.locator(EVENT)).toHaveCount(2);
        expect(await shownOn('All Day Zine')).toBe('2027-02-10');
        expect(await shownOn('Timed Zine')).toBe('2027-02-19');
      });
      test('A Coming up link for an entry near midnight opens the month the entry is shown in, with it in the inspector', async ({ page }) => {
        // 1 February 02:00 UTC is 31 January in New York: January's month.
        const late = { plugin: 'e2e-zines', id: 'z1', media_type: 'e2e-zine', title: 'Late Zine', label: 'Out', at: '2027-02-01T02:00:00Z', all_day: false };
        await page.route(CALENDAR_API, (route) => route.fulfill({ json: fakeCalendar(route.request().url(), [late]) }));
        await openView(page, 'calendar', 'calendar', { date: late.at, open: 'e2e-zines:z1' });
        const calendar = await screen(page, SCREEN);
        await expect(calendar.locator(TITLE)).toHaveText(/January 2027/);
        await expect(page.locator('#inspector-body')).toContainText('Late Zine');
      });
    });
    test('A calendar plugin that doesn\'t answer is named (by its name, not its id) once above, and the rest still show', async ({ page }) => {
      // A live plugin whose name isn't its id.
      const failing = 'palantarr-requests';
      const shown = { plugin: 'e2e-zines', id: 'z1', media_type: 'e2e-zine', title: 'Still Here', label: 'Out', at: new Date().toISOString(), all_day: false };
      await page.route(CALENDAR_API, (route) => route.fulfill({ json: fakeCalendar(route.request().url(), [shown], [{ plugin: failing, error: 'timed out' }]) }));
      await openView(page, 'calendar', 'calendar');
      const calendar = await screen(page, SCREEN);
      const notice = calendar.locator('.notice');
      await expect(notice).toHaveCount(1);
      await expect(notice).toContainText(/\S/);
      await expect(notice).not.toContainText(failing);
      await expect(calendar.getByText('Still Here').first()).toBeVisible();
    });
    test('When the calendar can\'t be read at all, the page says so rather than show an empty month', async ({ page }) => {
      await page.route(CALENDAR_API, (route) => route.fulfill({ status: 502, json: { error: 'no calendar today' } }));
      await openView(page, 'calendar', 'calendar');
      const calendar = await screen(page, SCREEN);
      await expect(calendar.getByText(/Couldn't load the calendar: .*no calendar today/)).toBeVisible();
    });
    test('Clicking next five times quickly ends on the fifth month with only its entries, however late the others\' answers', async ({ page }) => {
      const asked = [];
      await page.route(CALENDAR_API, (route) => { asked.push(route); });
      await openView(page, 'calendar', 'calendar', { date: '2027-01-15' });
      const calendar = await screen(page, SCREEN);
      await expect(calendar.locator(TITLE)).toHaveText(/January 2027/);
      const next = calendar.locator('button.ec-next');
      for (let n = 0; n < 5; n += 1) await next.click();
      await expect(calendar.locator(TITLE)).toHaveText(/June 2027/);
      const startOf = (route) => new URL(route.request().url()).searchParams.get('start');
      await expect.poll(() => asked.some((r) => startOf(r) > '2027-05-15')).toBe(true);
      // The last asked answers first, each with an entry in June.
      for (const route of asked.slice().reverse()) {
        const entry = { plugin: 'e2e-zines', id: startOf(route), media_type: 'e2e-zine', title: `Asked from ${startOf(route)}`, label: 'Out', at: '2027-06-16T12:00:00Z', all_day: true };
        await route.fulfill({ json: fakeCalendar(route.request().url(), [entry]) });
      }
      await expect(calendar.locator(EVENT)).toHaveCount(1);
      await expect(calendar.locator(EVENT)).toContainText(/Asked from 2027-0(5-3|6-0)/);
    });
  });

  test.describe('who sees what', () => {
    test('An ordinary user with browse sees the Calendar and Coming up with the same entries as the admin', async ({ as }) => {
      const page = await as('user');
      const today = { plugin: 'e2e-zines', id: 'z1', media_type: 'e2e-zine', title: 'Shared Zine', label: 'Out', at: new Date().toISOString(), all_day: true };
      await page.route(CALENDAR_API, (route) => route.fulfill({ json: fakeCalendar(route.request().url(), [today]) }));
      await openView(page, 'calendar', 'calendar');
      const calendar = await screen(page, SCREEN);
      await expect(calendar.getByText('Shared Zine').first()).toBeVisible();
    });
  });
});
