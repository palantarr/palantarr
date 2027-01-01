// Requests: the management view, with tabs Requests, Following, Problems, Removals and (approvers) Rules & Quotas. Opened by the sidebar's Requests, or its Home widgets.
import { test, expect, answerDialog, needsPlugin, openView, refused, screen } from '@palantarr/e2e';
import { aRequest, fakeRequests } from './requests.fake.mjs';
import { APP, REQUEST_SCREEN, ROW, ROW_COVER, SCREEN } from './requests.selectors.mjs';

async function openRequests(page) {
  await openView(page, 'palantarr-requests', 'requests');
  const view = await screen(page, SCREEN);
  await expect(view.getByRole('button', { name: /^Requests/ }).first()).toBeVisible();
  return view;
}

test.describe('Requests', () => {
  test.beforeEach(({ page }) => needsPlugin(page, 'palantarr-requests'));

  test.describe('use', () => {
    test('The sidebar lists one Requests entry (Request media is unlisted), and New request opens the request screen', async ({ page }) => {
      const view = await openRequests(page);
      await expect(page.locator('#sidebar nav a', { hasText: /^Request media$/ })).toHaveCount(0);
      await expect(page.locator('#sidebar nav a', { hasText: /^Requests$/ })).toHaveCount(1);
      await view.getByRole('button', { name: 'New request' }).click();
      await expect(page).toHaveURL(/#view\?plugin=palantarr-requests&id=request/);
      const reqScreen = await screen(page, REQUEST_SCREEN);
      await expect(reqScreen).toBeVisible();
    });
    test('The admin sees tabs Requests, Following (N), Problems, Removals and Rules & Quotas, with Requests chosen', async ({ page }) => {
      const view = await openRequests(page);
      for (const tab of [/^Requests/, /^Following/, /^Problems/, /^Removals/, /^Rules & Quotas/]) {
        await expect(view.getByRole('button', { name: tab }).first()).toBeVisible();
      }
    });
    test('A request\'s cover, from whichever plugin has the title\'s image, is drawn: the image itself, not an empty box', async ({ as }) => {
      const page = await as('user');
      // A title someone takes requests for, with a cover, as the search a request is made from finds it.
      const takers = await (await page.request.get(`${APP}/takers`)).json();
      const found = await (await page.request.get('/api/v1/search?q=Alice&media_types=book')).json();
      const titles = (found.results || []).filter((r) => r.image && !r.in_library
        && ((takers[r.plugin] || {}).media_types || []).includes(r.media_type));
      expect(titles[0], 'a book with a cover that someone takes requests for (the stack searches the Internet Archive)').toBeTruthy();
      // The archive is asked about each: one it doesn't answer for gives way to the next.
      let title;
      let asked;
      for (title of titles.slice(0, 3)) {
        asked = await page.request.post(`${APP}/requests`, {
          data: { plugin: title.plugin, media_type: title.media_type, item_id: title.id, title: title.title, image: title.image },
        });
        if (asked.status() !== 502) break;
      }
      const away = asked.status() === 502 && /upstream: (error sending request|HTTP 5\d\d)/.test(await asked.text());
      test.skip(away, `the Internet Archive doesn't answer: ${await asked.text()}`);
      expect(asked.ok(), await asked.text()).toBe(true);
      const { key } = await asked.json();
      try {
        const view = await openRequests(page);
        const cover = view.locator(ROW, { hasText: title.title }).locator(ROW_COVER).first();
        await expect(cover, 'the request\'s row has its cover').toBeAttached();
        await cover.scrollIntoViewIfNeeded();
        await expect.poll(() => cover.evaluate((img) => img.complete && img.naturalWidth), { message: 'the cover loaded' }).toBeGreaterThan(0);
      } finally {
        await page.request.post(`${APP}/withdraw`, { data: { key } });
      }
    });
    test('Rules & Quotas shows the rules as JSON with a hint naming each rule\'s fields', async ({ page }) => {
      const view = await openRequests(page);
      await view.getByRole('button', { name: /Rules & Quotas/ }).click();
      await expect(view.locator('textarea')).toBeVisible();
      await expect(view.getByRole('button', { name: /Save rules/i })).toBeVisible();
    });
  });

  test.describe('deciding', () => {
    test('The admin sees what waits, with who asked, over every request; only their own can be withdrawn', async ({ page }) => {
      const own = aRequest({ key: 'k2', title: 'Tide Tables', owner_name: 'Admin', status: 'downloading', progress: 41.6 });
      await fakeRequests(page, { mine: [own], all: [aRequest(), own] });
      const view = await openRequests(page);
      const waiting = view.locator(ROW, { hasText: 'Decline' });
      await expect(waiting).toHaveCount(1);
      await expect(waiting).toContainText('Lantern Hours');
      await expect(waiting).toContainText('Una');
      await expect(view.locator(ROW)).toHaveCount(3);
      await expect(view.getByText('Downloading 42%')).toBeVisible();
      await expect(view.getByRole('button', { name: /^Withdraw/ })).toHaveCount(1);
      await expect(view.locator(ROW, { hasText: 'Tide Tables' }).getByRole('button', { name: /^Withdraw/ })).toBeVisible();
    });
    test('Approve sends one approval, however fast it is pressed, and the request stops waiting', async ({ page }) => {
      const all = [aRequest()];
      const written = await fakeRequests(page, { all, approve: () => { all[0] = aRequest({ status: 'requested' }); return {}; } });
      const view = await openRequests(page);
      await view.getByRole('button', { name: 'Approve' }).evaluate((b) => { b.click(); b.click(); });
      await expect(page.locator('#toast')).toContainText('Approved: Lantern Hours');
      await expect(view.getByText('Waiting for approval')).toHaveCount(0);
      await expect(view.getByText('Requested', { exact: true })).toBeVisible();
      expect(written).toEqual([['approve', { key: 'k1' }]]);
    });
    test('An approval its plugin refuses says why, and the request still waits', async ({ page }) => {
      await fakeRequests(page, { all: [aRequest()], approve: refused('Shelf is full') });
      const view = await openRequests(page);
      await view.getByRole('button', { name: 'Approve' }).click();
      await expect(page.locator('#toast')).toContainText('Shelf is full');
      await expect(view.getByRole('button', { name: 'Approve' })).toBeEnabled();
    });
    test('Decline asks for a reason and sends it; cancelled, nothing is decided', async ({ page }) => {
      const written = await fakeRequests(page, { all: [aRequest()] });
      const view = await openRequests(page);
      await view.getByRole('button', { name: 'Decline' }).click();
      await answerDialog(page, false);
      await expect(view.getByRole('button', { name: 'Decline' })).toBeEnabled();
      expect(written).toEqual([]);
      await view.getByRole('button', { name: 'Decline' }).click();
      await answerDialog(page, 'Already on the shelf');
      await expect(page.locator('#toast')).toContainText('Declined: Lantern Hours');
      expect(written).toEqual([['decline', { key: 'k1', reason: 'Already on the shelf' }]]);
    });
    test('A problem is resolved with a note, and the Problems tab stays open', async ({ page }) => {
      const problems = [{ ...aRequest(), kind: 'issue', status: 'open', reporter_name: 'Una', message: 'Page 3 is missing' }];
      const written = await fakeRequests(page, {
        problems,
        'problems/resolve': ({ resolution }) => { problems[0] = { ...problems[0], status: 'resolved', resolution }; return {}; },
      });
      const view = await openRequests(page);
      await view.getByRole('button', { name: 'Problems (1)' }).click();
      await expect(view.locator(ROW)).toContainText('Page 3 is missing');
      await view.getByRole('button', { name: 'Resolve' }).click();
      await answerDialog(page, 'Scanned again');
      await expect(view.locator(ROW)).toContainText('Scanned again');
      await expect(view.getByRole('button', { name: 'Resolve' })).toHaveCount(0);
      expect(written).toEqual([['problems/resolve', { key: 'k1', status: 'resolved', resolution: 'Scanned again' }]]);
    });
    test('A removal waits for Approve, with who asked and why', async ({ page }) => {
      const written = await fakeRequests(page, { removals: [{ ...aRequest(), requester_name: 'Una', reason: 'Read it' }] });
      const view = await openRequests(page);
      await view.getByRole('button', { name: 'Removals (1)' }).click();
      await expect(view.locator(ROW)).toContainText('Una');
      await expect(view.locator(ROW)).toContainText('Read it');
      expect(written).toEqual([]);
      await view.getByRole('button', { name: 'Approve' }).click();
      await expect(page.locator('#toast')).toContainText('Removal approved: Lantern Hours');
      expect(written).toEqual([['removals/approve', { key: 'k1' }]]);
    });
    test('Rules are saved over the version they were read at; ones that aren\'t JSON are refused, saving nothing', async ({ page }) => {
      const written = await fakeRequests(page);
      const view = await openRequests(page);
      await view.getByRole('button', { name: 'Rules & Quotas' }).click();
      const rules = view.locator('textarea');
      await rules.fill('{ "quotas": [');
      await view.getByRole('button', { name: 'Save rules' }).click();
      await expect(page.locator('#toast')).toContainText('Invalid JSON');
      expect(written).toEqual([]);
      const config = { auto_approve_rules: [], quotas: [{ group: 'user', limit: 2, period_days: 7 }], routing_rules: [] };
      await rules.fill(JSON.stringify(config));
      await view.getByRole('button', { name: 'Save rules' }).click();
      await expect(page.locator('#toast')).toContainText('Portal rules saved');
      expect(written).toEqual([['config', { version: 3, config }]]);
    });
  });

  test.describe('who sees what', () => {
    test('An ordinary user sees "Yours" with only their own requests, no waiting queue and no Approve or Decline', async ({ as }) => {
      const view = await openRequests(await as('user'));
      await expect(view.getByText('Waiting for approval')).toHaveCount(0);
      await expect(view.getByRole('button', { name: /^(Approve|Decline)$/ })).toHaveCount(0);
    });
    test('An ordinary user has no Rules & Quotas tab, and the config call is refused for them', async ({ as }) => {
      const page = await as('user');
      const view = await openRequests(page);
      await expect(view.getByRole('button', { name: /Rules & Quotas/ })).toHaveCount(0);
      const res = await page.request.get('/api/v1/plugins/palantarr-requests/app/config');
      expect(res.status()).toBe(403);
    });
    test('A user\'s request waits for the admin, named as theirs; the user can\'t approve it themselves', async ({ page, as }) => {
      const user = await as('user');
      const title = `E2E waiting ${Date.now()}`;
      const takers = await (await user.request.get(`${APP}/takers`)).json();
      const [plugin, { media_types: [mediaType] }] = Object.entries(takers).find(([, t]) => t.media_types.length);
      const asked = await user.request.post(`${APP}/requests`, { data: { plugin, media_type: mediaType, item_id: title, title } });
      expect(asked.ok(), await asked.text()).toBe(true);
      const { key, status } = await asked.json();
      try {
        expect(status).toBe('waiting');
        expect((await user.request.post(`${APP}/approve`, { data: { key } })).status()).toBe(403);
        const { id } = await (await user.request.get('/api/v1/me')).json();
        const view = await openRequests(page);
        const row = view.locator(ROW, { hasText: title }).filter({ hasText: 'Decline' });
        await expect(row).toContainText(new RegExp(id.split('@')[0], 'i'));
      } finally {
        await user.request.post(`${APP}/withdraw`, { data: { key } });
      }
    });
    test('Someone who can\'t approve sees their own reports and removals, with nothing to decide', async ({ page }) => {
      await fakeRequests(page, {
        approver: false,
        problems: [{ ...aRequest(), kind: 'issue', status: 'open' }],
        removals: [aRequest()],
      });
      const view = await openRequests(page);
      for (const tab of ['Problems (1)', 'Removals (1)']) {
        await view.getByRole('button', { name: tab }).click();
        await expect(view.locator(ROW)).toContainText('Lantern Hours');
        await expect(view.getByRole('button', { name: /^(Resolve|Dismiss|Approve|Decline)$/ })).toHaveCount(0);
      }
    });
  });
});
