// Your settings' Copies in your own storage: linked, how its copies went, and one brought back. Its answers are a
// stand-in's here: what makes the copies is held to real storage by the live test own_storage.rs.
import { test, expect } from '@palantarr/e2e';
import { USER_NAME } from './shell.selectors.mjs';
import { parted } from './my-data.selectors.mjs';

const API = /\/api\/v1\/my-data\/storage(\/.*)?$/;
const FIELDS = [
  { id: 'room', label: 'Room', kind: 'text', required: true },
  { id: 'key', label: 'Key', kind: 'secret', required: true },
  { id: 'note', label: 'Key file', kind: 'secret', multiline: true },
];
const OFFERED = [{ plugin: 'probe', name: 'Probe', kinds: [{ id: 'shelf', label: 'A shelf', fields: FIELDS }] }];
const COPY = 'my-data-20260301T100000Z-ab';
const linked = (more = {}) => ({
  id: 'ab', plugin: 'probe', kind: 'shelf', label: 'A shelf', values: { room: 'attic' }, secrets: ['key'],
  options: { when: 'soon', keep: 7, form: 'files' }, copied_at: '2026-03-01T10:00:00Z', checked_at: '2026-03-01T10:00:00Z',
  files: 12, bytes: 2048, ...more,
});

/** Answers for the server on `page`, as `state` is then; what was sent, in order. */
async function standIn(page, state) {
  const sent = [];
  await page.route(API, async (route) => {
    const req = route.request();
    const what = req.url().split('/my-data/storage')[1];
    if (req.method() !== 'GET') sent.push({ method: req.method(), what, body: req.postDataJSON() });
    const answer = (json, status = 200) => route.fulfill({ status, json });
    if (what === '/trouble') return answer({ failing: [], uncopied: false, ...state.trouble });
    if (what === '/ab/copies') return answer({ copies: [{ name: COPY, made_at: '2026-03-01T10:00:00Z', form: 'files', ours: true }] });
    if (what === '/ab/bring') {
      const lines = [{ line: 'step', step: 'Saves', done: 1, of: 2 }, state.brought];
      return route.fulfill({ contentType: 'application/x-ndjson', body: `${lines.map((l) => JSON.stringify(l)).join('\n')}\n` });
    }
    if (req.method() === 'GET') return answer({ offered: OFFERED, unasked: [], ...state.all });
    if (req.method() === 'DELETE') { state.all = { linked: [] }; return route.fulfill({ status: 204 }); }
    if (state.refuses) return answer({ error: state.refuses }, 422);
    state.all = { linked: [linked()] };
    return answer(linked(), what === '' ? 201 : what === '/ab/copy' ? 202 : 200);
  });
  return sent;
}

async function card(page) {
  await page.goto('/app.html#home');
  await page.locator(USER_NAME).click();
  return page.getByRole('dialog', { name: 'Your settings' }).locator('.card', { has: page.getByRole('heading', { name: 'Copies in your own storage' }) });
}

test.describe('Copies in your own storage', () => {
  test.describe('use', () => {
    test('Storage is linked by what its kind asks for, and its secret isn\'t shown again', async ({ page }) => {
      const sent = await standIn(page, { all: { linked: [] } });
      const own = await card(page);
      await expect(own).toContainText('Copies are ordinary files');
      await own.getByRole('button', { name: 'Link storage…' }).click();
      await own.getByRole('button', { name: 'Link', exact: true }).click();
      await expect(own).toContainText('Room is needed');
      expect(sent).toEqual([]);
      await own.getByLabel('Room *').fill('attic');
      await own.getByLabel('Key *').fill('s3cret');
      await own.getByLabel('Key file').fill('one\ntwo');
      await own.getByLabel('When').selectOption('daily');
      await own.getByRole('button', { name: 'Link', exact: true }).click();
      await expect(own.getByRole('region', { name: 'A shelf' })).toContainText('12 files, 2 KiB');
      expect(sent[0].body).toEqual({
        plugin: 'probe', kind: 'shelf', values: { room: 'attic', key: 's3cret', note: 'one\ntwo' }, options: { when: 'daily', keep: 7, form: 'files', leave_out: [] },
      });
      await own.getByRole('button', { name: 'Change…' }).click();
      await own.getByText('Where it goes, and the sign-in').click();
      await expect(own.getByLabel('Key *')).toHaveValue('');
      await expect(own.getByLabel('Room *')).toHaveValue('attic');
    });
    test('What\'s left out of the copies is unticked, and stays so', async ({ page }) => {
      const sent = await standIn(page, { all: { linked: [linked({ options: { when: 'soon', keep: 7, form: 'files', leave_out: ['gone/lists'] } })] } });
      await parted(page);
      const own = await card(page);
      await own.getByRole('button', { name: 'Change…' }).click();
      await own.getByText('Left out: gone/lists').click();
      await own.getByRole('checkbox', { name: 'Saved games' }).uncheck();
      await expect(own.getByText('Left out: Saved games, gone/lists')).toBeVisible();
      await own.getByRole('button', { name: 'Save', exact: true }).click();
      await expect(own.getByRole('button', { name: 'Save', exact: true })).toHaveCount(0);
      expect(sent.at(-1).body.options.leave_out).toEqual(['gone/lists', 'probe/saves']);
    });
    test('A copy is brought back from its list, and unlinking leaves the copies', async ({ page }) => {
      const state = { all: { linked: [linked()] }, brought: { line: 'brought', added: 3, there: 1, both: 0, waiting: [], left_out: [] } };
      const sent = await standIn(page, state);
      const own = await card(page);
      await own.getByRole('button', { name: 'Copies…' }).click();
      await own.getByRole('button', { name: 'Bring it back' }).click();
      await expect(own.getByRole('status').filter({ hasText: '3 brought back.' })).toBeVisible();
      expect(sent.at(-1).body).toEqual({ copy: COPY });
      await own.getByRole('button', { name: 'Unlink' }).click();
      const asked = page.getByRole('dialog', { name: 'Unlink A shelf?' });
      await expect(asked).toContainText('The copies already there stay');
      await asked.getByRole('button', { name: 'OK', exact: true }).click();
      await expect(own.getByRole('region')).toHaveCount(0);
    });
  });

  test.describe('edges', () => {
    test('Storage that refuses the sign-in says so where it\'s linked, and what was typed stays', async ({ page }) => {
      await standIn(page, { all: { linked: [] }, refuses: 'the key isn\'t the shelf\'s' });
      const own = await card(page);
      await own.getByRole('button', { name: 'Link storage…' }).click();
      await own.getByLabel('Room *').fill('attic');
      await own.getByLabel('Key *').fill('wrong');
      await own.getByRole('button', { name: 'Link', exact: true }).click();
      await expect(own).toContainText('the key isn\'t the shelf\'s');
      await expect(own.getByLabel('Room *')).toHaveValue('attic');
    });
    test('A copy being made says its step, and one that fails says what to do', async ({ page }) => {
      const state = { all: { linked: [linked({ running: { step: 'Sending Orbit Line', done: 1024, of: 2048 } })] } };
      await standIn(page, state);
      const own = await card(page);
      await expect(own).toContainText('Sending Orbit Line…');
      await expect(own).toContainText('1 KiB of 2 KiB');
      state.all = { linked: [linked({ failure: { error: 'the key was refused', refused: true, since: '2026-03-02T10:00:00Z', at: '2026-03-02T10:00:00Z' } })] };
      await expect(own).toContainText(/the key was refused\. Give it another sign-in with Change/);
    });
    test('Copies that don\'t arrive are said on opening the app, with the way there', async ({ page }) => {
      const failing = [{ label: 'A shelf', since: '2026-03-02T10:00:00Z' }];
      await standIn(page, { all: { linked: [linked()] }, trouble: { failing } });
      await page.goto('/app.html#home');
      const bar = page.locator('#update-banner');
      await expect(bar).toContainText('Copies of your data aren\'t reaching your storage (A shelf)');
      await bar.getByRole('button', { name: 'Your settings' }).click();
      await expect(page.getByRole('dialog', { name: 'Your settings' })).toBeVisible();
    });
    test('What a plugin waits for is said, and looked at again by itself', async ({ page }) => {
      const state = { all: { linked: [], offered: [{ ...OFFERED[0], not_ready: 'the probe is being fetched' }] } };
      await standIn(page, state);
      const own = await card(page);
      await expect(own).toContainText('Probe: the probe is being fetched');
      state.all = { linked: [] };
      await expect(own.getByRole('button', { name: 'Link storage…' })).toBeVisible({ timeout: 15_000 });
    });
  });
});
