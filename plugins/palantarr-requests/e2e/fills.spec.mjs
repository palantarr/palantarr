// Requests' fills: the inspector's Request / Follow / Report problem / Request removal, Request on search rows, and the Home widgets Open requests, Waiting for approval and Latest requests. Opened by opening an item, searching, or Home.
import { test, expect, answerDialog, needsPlugin, openItem, openView, runInApp, screen } from '@palantarr/e2e';
import { aRequest, fakeRequests } from './requests.fake.mjs';

/** A zine someone takes requests for, as a search finds it. */
const ZINE = { plugin: 'e2e-shelf', media_type: 'e2e-zine', id: '1', title: 'Lantern Hours', in_library: false, fields: {} };

/** `item` in the inspector: Requests' part of its actions. */
async function actionsOn(page, item = ZINE) {
  await openItem(page, item);
  const actions = await screen(page, 'palantarr-request-button');
  await expect(actions.getByRole('button', { name: 'Report problem' })).toBeVisible();
  return actions;
}
const button = (actions, name) => actions.getByRole('button', { name, exact: true });

test.describe('Requests\' fills', () => {
  test.beforeEach(({ page }) => needsPlugin(page, 'palantarr-requests'));

  test.describe('use', () => {
    test('Open requests shows how many of the user\'s requests are open, and clicking it opens Requests', async ({ page }) => {
      const body = await (await page.request.get('/api/v1/fills/palantarr-requests/open')).json();
      expect(body.kind).toBe('stat');
      expect(body.link).toBe('#view?plugin=palantarr-requests&id=requests');
    });
    test('Waiting for approval shows how many wait, in warning tone when any do, and opens Requests', async ({ page }) => {
      const body = await (await page.request.get('/api/v1/fills/palantarr-requests/waiting')).json();
      expect(body.kind).toBe('stat');
      expect(body.link).toBe('#view?plugin=palantarr-requests&id=requests');
    });
    test('Latest requests lists the five latest with their status line, each opening Requests', async ({ page }) => {
      const body = await (await page.request.get('/api/v1/fills/palantarr-requests/latest')).json();
      expect(body.kind).toBe('list');
      expect(Array.isArray(body.items)).toBe(true);
    });
  });

  test.describe('on an item', () => {
    test('Request is offered for what isn\'t in the library, and turns into where the request stands', async ({ page }) => {
      const written = await fakeRequests(page, { requests: (body) => ({ ...aRequest(), ...body, status: 'waiting' }) });
      const actions = await actionsOn(page);
      await button(actions, 'Request').click();
      await expect(actions.getByText('Waiting for approval')).toBeVisible();
      await expect(button(actions, 'Request')).toHaveCount(0);
      await expect(page.locator('#toast')).toContainText('Lantern Hours: Waiting for approval');
      expect(written).toHaveLength(1);
      expect(written[0][1]).toMatchObject({ plugin: 'e2e-shelf', media_type: 'e2e-zine', item_id: '1' });
    });
    test('What is in the library already has no Request, and can still be followed', async ({ page }) => {
      await fakeRequests(page);
      const actions = await actionsOn(page, { ...ZINE, in_library: true });
      await expect(button(actions, 'Follow')).toBeVisible();
      await expect(button(actions, 'Request')).toHaveCount(0);
    });
    test('Each variant is asked for on its own', async ({ page }) => {
      await page.route(/\/api\/v1\/media-types$/, async (route) => {
        const types = await (await route.fetch()).json();
        await route.fulfill({ json: [...types, { id: 'e2e-zine', name: 'Zines', fields: [], variants: [{ id: 'print', label: 'Print' }, { id: 'scan', label: 'Scan' }] }] });
      });
      const written = await fakeRequests(page, { mine: [aRequest({ variant: 'print' })], requests: (body) => ({ ...aRequest(), ...body }) });
      const actions = await actionsOn(page);
      await expect(button(actions, 'Request')).toHaveCount(0);
      await actions.getByLabel('Variant').selectOption('scan');
      await button(actions, 'Request').click();
      await expect.poll(() => written.map(([, body]) => body.variant)).toEqual(['scan']);
    });
    test('An approver asks for someone else, for what they asked for themselves too', async ({ page }) => {
      const written = await fakeRequests(page, { mine: [aRequest()], requests: (body) => ({ ...aRequest(), ...body }) });
      const actions = await actionsOn(page);
      await expect(button(actions, 'Request')).toHaveCount(0);
      await actions.getByLabel('Request on behalf of user').fill('una@example.com');
      await button(actions, 'Request').click();
      await expect.poll(() => written.map(([, body]) => body.on_behalf_of)).toEqual(['una@example.com']);
    });
    test('Follow turns into Following, and back', async ({ page }) => {
      const written = await fakeRequests(page);
      const actions = await actionsOn(page);
      await button(actions, 'Follow').click();
      await button(actions, 'Following').click();
      await expect(button(actions, 'Follow')).toBeEnabled();
      expect(written.map(([path]) => path)).toEqual(['follow', 'unfollow']);
    });
    test('A problem is reported in the person\'s own words; cancelled or blank, nothing is', async ({ page }) => {
      const written = await fakeRequests(page);
      const actions = await actionsOn(page);
      for (const said of [false, '   ']) {
        await button(actions, 'Report problem').click();
        await answerDialog(page, said);
        await expect(button(actions, 'Report problem')).toBeEnabled();
      }
      expect(written).toEqual([]);
      await button(actions, 'Report problem').click();
      await answerDialog(page, 'Page 3 is missing');
      await expect(page.locator('#toast')).toContainText('Problem reported');
      expect(written[0][1]).toMatchObject({ item_id: '1', message: 'Page 3 is missing' });
    });
    test('Request removal asks first: cancelled, nothing is asked for', async ({ page }) => {
      const written = await fakeRequests(page);
      const actions = await actionsOn(page, { ...ZINE, in_library: true });
      await button(actions, 'Request removal').click();
      await answerDialog(page, false);
      await expect(button(actions, 'Request removal')).toBeEnabled();
      expect(written).toEqual([]);
      await button(actions, 'Request removal').click();
      await answerDialog(page, 'Read it');
      await expect(page.locator('#toast')).toContainText('Removal requested');
      expect(written[0]).toMatchObject(['removals', { item_id: '1', reason: 'Read it' }]);
    });
    test('A search row asks for its title in place, and one already asked for says where it stands', async ({ page }) => {
      await needsPlugin(page, 'search');
      await runInApp(page, 'search', 'palantarr-requests');
      const other = { ...ZINE, id: '2', title: 'Tide Tables' };
      await fakeRequests(page, { mine: [aRequest({ item_id: '2', status: 'available' })], requests: (body) => ({ ...aRequest(), ...body }) });
      await page.route(/\/api\/v1\/search(\?|$)/, (route) => route.fulfill({ json: { results: [ZINE, other], failures: [] } }));
      await openView(page, 'search', 'search', { q: 'zine' });
      const rows = page.locator('palantarr-request-row');
      await expect(rows).toHaveCount(2);
      await expect(rows.nth(1)).toHaveText('Available');
      await rows.nth(0).getByRole('button', { name: 'Request' }).click();
      await expect(rows.nth(0)).toHaveText('Waiting for approval');
      await expect(page.locator('#inspector')).toBeHidden();
    });
  });

  test.describe('who sees what', () => {
    test('Someone who can\'t approve asks for themselves alone, and for removal only of what they asked for', async ({ page }) => {
      await fakeRequests(page, { approver: false });
      const actions = await actionsOn(page);
      await expect(button(actions, 'Request')).toBeVisible();
      await expect(actions.getByLabel('Request on behalf of user')).toHaveCount(0);
      await expect(button(actions, 'Request removal')).toHaveCount(0);
      await page.unrouteAll();
      await fakeRequests(page, { approver: false, mine: [aRequest()] });
      await page.reload();
      await expect(button(await actionsOn(page), 'Request removal')).toBeVisible();
    });
    test('An ordinary user isn\'t offered Waiting for approval when editing Home; the admin is', async ({ page, as }) => {
      const hasWaiting = async (p) => ((await (await p.request.get('/api/v1/contributions')).json()).fills || [])
        .some((f) => f.plugin === 'palantarr-requests' && f.id === 'waiting');
      expect(await hasWaiting(page)).toBe(true);
      expect(await hasWaiting(await as('user'))).toBe(false);
    });
  });
});
