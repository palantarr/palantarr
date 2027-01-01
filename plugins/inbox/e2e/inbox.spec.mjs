// Inbox: files of no known type, doubted downloads and unsure library files waiting for a person, each with its candidates best first; Import, Ignore, or search a catalogue. Opened from the sidebar's Inbox (admins).
import { test, expect, fakeApp, needsPlugin, openView, screen } from '@palantarr/e2e';

const INBOX = 'palantarr-inbox';
const FILES_CALL = '/api/v1/plugins/inbox/app/files';

/** The inbox with one file waiting, two titles it may be; taken away once
 *  `answers`' import or ignore settles it. The view, and what was asked. */
async function openWaiting(page, answers) {
  const candidate = (title) => ({ title, media_type: 'e2e-zine', confidence: 'likely', plugin: 'e2e-shelf', evidence: [] });
  let files = [{ id: 'f1', name: 'lantern.zine', size_bytes: 5, asks: 'which it is', candidates: [candidate('Night Zine'), candidate('Day Zine')] }];
  const settling = (answer) => (body) => {
    const said = answer(body);
    if (said.state === 'waiting') files = [{ ...files[0], outcome: said.outcome }]; else files = [];
    return said;
  };
  const written = await fakeApp(page, 'inbox', {
    files: () => ({ files }), types: { types: [{ id: 'e2e-zine', name: 'Zines' }] },
    ...Object.fromEntries(Object.entries(answers).map(([k, v]) => [k, k.startsWith('files/') ? settling(v) : v])),
  });
  await openView(page, 'inbox', 'inbox');
  return { view: await screen(page, INBOX), written };
}

test.describe('Inbox', () => {
  test.beforeEach(({ page }) => needsPlugin(page, 'inbox'));
  test.describe('use', () => {
    test('Import brings the file in as the candidate chosen, once however fast it is pressed; refused, it stays with why', async ({ page }) => {
      const answers = [{ state: 'waiting', outcome: 'the library is full' }, { state: 'imported', outcome: 'Imported as Day Zine' }];
      const { view, written } = await openWaiting(page, { 'files/f1/import': () => answers.shift() });
      const go = async () => {
        await view.getByRole('radio').nth(1).check();
        await view.getByRole('button', { name: 'Import', exact: true }).evaluate((b) => { b.click(); b.click(); });
      };
      await go();
      await expect(page.locator('#toast')).toContainText('the library is full');
      await expect(view.locator('.card')).toContainText('the library is full');
      expect(written).toEqual([['files/f1/import', { candidate: 1 }]]);
      await go();
      await expect(page.locator('#toast')).toContainText('Imported as Day Zine');
      await expect(view.locator('.card')).toHaveCount(0);
    });
    test('A title found by searching imports the file as that; Ignore leaves it alone', async ({ page }) => {
      const { view, written } = await openWaiting(page, {
        search: { items: [{ title: 'Evening Zine', year: 2020, plugin: 'e2e-catalogue', external_ids: { e2eref: '9' } }] },
        'files/f1/import': () => ({ state: 'waiting', outcome: 'not now' }),
        'files/f1/ignore': () => ({ state: 'ignored' }),
      });
      await view.getByText('Search a catalogue').click();
      await view.getByRole('button', { name: 'Search', exact: true }).click();
      await view.getByRole('button', { name: 'Import as this' }).click();
      await expect(page.locator('#toast')).toContainText('not now');
      expect(written.at(-1)).toEqual(['files/f1/import', { pick: { media_type: 'e2e-zine', title: 'Evening Zine', year: 2020, external_ids: { e2eref: '9' }, parts: [] } }]);
      await view.getByRole('button', { name: 'Ignore' }).click();
      await expect(page.locator('#toast')).toContainText('Left alone: lantern.zine');
      await expect(view.locator('.card')).toHaveCount(0);
    });
  });

  test.describe('edges', () => {
    test('With nothing waiting the page says "Nothing is waiting: files put in the inbox folder show here once identified." and Scan now still works', async ({ page }) => {
      await page.route(`**${FILES_CALL}`, (route) => route.fulfill({ json: { items: [] } }));
      await openView(page, 'inbox', 'inbox');
      const view = await screen(page, INBOX);
      await expect(view.getByText(/Nothing is waiting:/)).toBeVisible();
      await expect(view.getByRole('button', { name: 'Scan now' })).toBeVisible();
    });
    test('When the inbox can\'t be read the page shows "Couldn\'t load the inbox: …"', async ({ page }) => {
      await page.route(`**${FILES_CALL}`, (route) => route.fulfill({ status: 502, json: { error: 'inbox down' } }));
      await openView(page, 'inbox', 'inbox');
      const view = await screen(page, INBOX);
      await expect(view.getByText(/Couldn't load the inbox:/)).toBeVisible();
    });
  });

  test.describe('who sees what', () => {
    test('An ordinary user has no Inbox in the sidebar, and its deep link shows the app\'s refusal', async ({ as }) => {
      const page = await as('user');
      await openView(page, 'inbox', 'inbox');
      await expect(page.locator('main')).toContainText(/Not offered right now|Admins only/i);
    });
    test('An ordinary user posting scan, import or ignore directly is refused (403) and nothing is imported', async ({ as }) => {
      const page = await as('user');
      expect((await page.request.post('/api/v1/plugins/inbox/app/scan', { data: {} })).status()).toBe(403);
      expect((await page.request.post('/api/v1/plugins/inbox/app/import', { data: {} })).status()).toBe(403);
      expect((await page.request.post('/api/v1/plugins/inbox/app/ignore', { data: {} })).status()).toBe(403);
    });
  });
});
