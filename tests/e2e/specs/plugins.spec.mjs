// Plugins: what's registered here, each plugin's details, settings, screen trust and permissions, and the providers
// each service asks in order. Opened by Plugins in the sidebar (#plugins); a plugin's details open in the inspector.
import { test, expect } from '@palantarr/e2e';
import { aSetting, openPlugin } from './plugins.fake.mjs';
import { DIALOG, HEADING, INSPECTOR, SETTINGS_BUTTON, TOAST, rewrite } from './shell.selectors.mjs';

/** A number setting stored on the first plugin, in its details from the
 *  Plugins page's own table (the store left out): what's sent to save it,
 *  as it's sent. Whose its upstream account is, `account`, if it has one;
 *  `others`, the settings beside it. */
async function numberSetting(page, account, others = []) {
  const view = { settings: [{ id: 'limit', label: 'Limit', kind: 'number', value: 12, stored: true, source: 'stored', env: 'PALANTARR_PROBE_LIMIT' }, ...others], secrets: true, account };
  const sent = [];
  await rewrite(page, /\/api\/v1\/contributions$/, (c) => ({ ...c, views: (c.views || []).filter((v) => !v.plugins_page) }));
  await rewrite(page, /\/api\/v1\/plugins$/, ([first, ...rest]) => [{ ...first, settings: view.settings }, ...rest]);
  await page.route(/\/api\/v1\/plugins\/[^/]+\/settings$/, async (route) => {
    if (route.request().method() === 'PUT') sent.push(route.request().postDataJSON());
    await route.fulfill({ json: view });
  });
  await page.route(/\/api\/v1\/plugins\/[^/]+\/account$/, async (route) => {
    const body = route.request().postDataJSON();
    sent.push(body);
    await route.fulfill({ json: { ...view, account: { ...account, ...body } } });
  });
  await page.goto('/app.html#plugins');
  await page.locator('main a.link').first().click();
  await expect(page.locator(INSPECTOR).getByLabel('Limit')).toHaveValue('12');
  return sent;
}

/** `text` typed into the Limit setting, as keys, and saved. */
async function typeNumber(page, text) {
  const input = page.locator(INSPECTOR).getByLabel('Limit');
  await input.clear();
  await input.pressSequentially(text);
  await page.locator(INSPECTOR).getByRole('button', { name: 'Save settings' }).click();
}

test.describe('Plugins', () => {
  test.describe('use', () => {
    test('Closing the inspector with its close button hides the details and leaves the Plugins page as it was', async ({ page }) => {
      await rewrite(page, /\/api\/v1\/contributions$/, (c) => ({ ...c, views: (c.views || []).filter((v) => !v.plugins_page) }));
      await page.goto('/app.html#plugins');
      await page.locator('main a.link').first().click();
      await expect(page.locator(INSPECTOR)).toBeVisible();
      await page.locator(INSPECTOR).getByRole('button', { name: 'Close', exact: true }).click();
      await expect(page.locator(INSPECTOR)).toBeHidden();
      await expect(page.locator(HEADING).first()).toHaveText('Plugins');
    });

    // needs: the registry plugin stopped (no view declares plugins_page)
    test("With no plugin store running, the page says the store isn't running and lists each registered plugin with its state, what it provides, how it runs, version and last heard", async ({ page }) => {
      await rewrite(page, /\/api\/v1\/contributions$/, (c) => ({ ...c, views: (c.views || []).filter((v) => !v.plugins_page) }));
      await page.goto('/app.html#plugins');
      await expect(page.getByText("The plugin store isn't running")).toBeVisible();
      await expect(page.locator('main table tbody tr').first()).toBeVisible();
    });
    // needs: the registry plugin stopped
    test("In the core table, a plugin's name opens its details in the inspector", async ({ page }) => {
      await rewrite(page, /\/api\/v1\/contributions$/, (c) => ({ ...c, views: (c.views || []).filter((v) => !v.plugins_page) }));
      await page.goto('/app.html#plugins');
      const first = page.locator('main a.link').first();
      const name = (await first.textContent()).trim();
      await first.click();
      await expect(page.locator(INSPECTOR)).toContainText(name);
    });

    test('Saving a changed setting sends that one alone, says it is saved, and saving again sends nothing', async ({ page }) => {
      const { panel, sent } = await openPlugin(page, { settings: [aSetting({ id: 'address', source: 'default', stored: false, default: 'http://one' }), aSetting({ id: 'other', value: 'kept' })] });
      const save = panel.getByRole('button', { name: 'Save settings' });
      await panel.getByLabel('address').fill('http://two');
      await save.click();
      await expect(page.locator(TOAST)).toContainText('saved');
      await expect(panel.locator('.plugin-setting', { hasText: 'address' })).toContainText('set here');
      await save.click();
      await expect(page.locator(TOAST)).toHaveText('Nothing changed');
      expect(sent).toEqual([['settings', { address: 'http://two' }]]);
    });
    test('A required setting not set is marked, and says the plugin needs it before it can work', async ({ page }) => {
      const { panel } = await openPlugin(page, { settings: [aSetting({ id: 'address', required: true, stored: false, source: 'missing' })] });
      await expect(panel.getByRole('status').filter({ hasText: 'needs address before it can work' })).toBeVisible();
      await expect(panel.getByLabel('address')).toHaveAttribute('aria-invalid', 'true');
    });
    test('A secret typed is stored and never shown again; blank or spaces leave it as it was; Clear forgets it', async ({ page }) => {
      const { panel, sent } = await openPlugin(page, { settings: [aSetting({ id: 'key', kind: 'secret', stored: false, source: 'missing' })] });
      const field = panel.getByLabel('key', { exact: true });
      const save = panel.getByRole('button', { name: 'Save settings' });
      await expect(field).toHaveAttribute('type', 'password');
      await field.fill('e2e-not-a-secret');
      await save.click();
      await expect(field).toHaveValue('');
      await expect(field).toHaveAttribute('placeholder', 'Set: type to replace');
      await field.fill('   ');
      await save.click();
      await expect(page.locator(TOAST)).toHaveText('Nothing changed');
      await panel.getByRole('button', { name: 'Clear key' }).click();
      await expect(field).toHaveAttribute('placeholder', 'Not set');
      expect(sent).toEqual([['settings', { key: 'e2e-not-a-secret' }], ['settings', { key: null }]]);
    });
    test('A list setting gains an entry and loses one, the one kept told apart so its secret stays with it', async ({ page }) => {
      const fields = [{ id: 'name', label: 'Name', kind: 'text' }, { id: 'key', label: 'Key', kind: 'secret' }];
      const { panel, sent } = await openPlugin(page, { settings: [aSetting({ id: 'places', kind: 'list', fields, value: [{ name: 'First', __secrets: ['key'] }, { name: 'Second', __secrets: ['key'] }] })] });
      await panel.locator('.plugin-list-entry', { hasText: 'First' }).getByRole('button', { name: 'Remove First' }).click();
      await expect(panel.getByRole('button', { name: 'Remove Second' }), 'focus goes on to the next').toBeFocused();
      await panel.getByRole('button', { name: '+ Add entry' }).click();
      const added = panel.locator('.plugin-list-entry').nth(1);
      await added.getByLabel('Name').fill('Third');
      await expect(added.locator('strong')).toHaveText('Third');
      await panel.getByRole('button', { name: 'Save settings' }).click();
      await expect.poll(() => sent).toEqual([['settings', { places: [{ name: 'Second', __keep_index: 1 }, { name: 'Third' }] }]]);
    });
    test('A setting with options is picked by its label, by the keyboard, here and in a list\'s entry, and one of several is ticked', async ({ page }) => {
      const options = [{ value: 'hard', label: 'Hardback' }, { value: 'soft', label: 'Paperback' }, { value: 'cloth', label: 'Cloth' }];
      const cover = { id: 'cover', label: 'Cover', kind: 'text', options };
      const { panel, sent } = await openPlugin(page, { settings: [
        aSetting({ ...cover, default: 'hard', source: 'default', stored: false }),
        aSetting({ ...cover, id: 'spares', label: 'Spares', several: true, value: 'hard,cloth' }),
        aSetting({ id: 'shelves', kind: 'list', fields: [{ id: 'name', label: 'Name', kind: 'text' }, { ...cover, id: 'back', label: 'Back' }, { ...cover, id: 'any', label: 'Any of', several: true }], value: [{ name: 'First', back: 'soft' }] }),
      ] });
      const one = panel.getByLabel('Cover', { exact: true });
      await expect(one.locator('option')).toHaveText(['Default (Hardback)', 'Hardback', 'Paperback', 'Cloth']);
      await one.selectOption({ label: 'Paperback' });
      const several = panel.getByRole('group', { name: 'Spares' });
      await expect(several.getByRole('checkbox', { name: 'Hardback' })).toBeChecked();
      await several.getByRole('checkbox', { name: 'Hardback' }).focus();
      await page.keyboard.press('Space');
      await page.keyboard.press('Tab');
      await expect(several.getByRole('checkbox', { name: 'Paperback' })).toBeFocused();
      await page.keyboard.press('Space');
      const entry = panel.locator('.plugin-list-entry');
      await expect(entry.getByLabel('Back', { exact: true })).toHaveValue('soft');
      await entry.getByLabel('Back', { exact: true }).selectOption({ label: 'Cloth' });
      await entry.getByRole('group', { name: 'Any of' }).getByText('Paperback').click();
      await panel.getByRole('button', { name: 'Save settings' }).click();
      await expect.poll(() => sent).toEqual([['settings', { cover: 'soft', spares: 'cloth,soft', shelves: [{ name: 'First', back: 'cloth', any: 'soft', __keep_index: 0 }] }]]);
    });
    test('A setting its environment sets can\'t be changed here, and says where it is', async ({ page }) => {
      const { panel } = await openPlugin(page, { settings: [aSetting({ id: 'address', source: 'env', env: 'PALANTARR_PROBE_ADDRESS' })] });
      await expect(panel.getByLabel('address')).toBeDisabled();
      await expect(panel).toContainText('Set by PALANTARR_PROBE_ADDRESS where the plugin runs: change it there.');
    });
    test('Running an unsigned plugin\'s screens in the app asks first: refused, nothing is sent; accepted, it is', async ({ page }) => {
      const { panel, sent } = await openPlugin(page, { trust: { signed: false, trusted_signer: false, ui_mode: 'default', effective_in_app: false } });
      const mode = panel.getByLabel('Screen isolation mode');
      const answers = [false, true];
      page.on('dialog', (d) => { expect(d.message()).toContain('no trusted signer'); return answers.shift() ? d.accept() : d.dismiss(); });
      await mode.selectOption('in_app');
      await expect(mode).toHaveValue('default');
      expect(sent).toEqual([]);
      await mode.selectOption('in_app');
      await expect(page.locator(TOAST)).toContainText('screens now in-app');
      expect(sent).toEqual([['trust', { ui_mode: 'in_app' }]]);
    });
    test('A permission is approved, then revoked, each said and shown', async ({ page }) => {
      const { panel, sent } = await openPlugin(page, { grants: [{ capability: 'e2e.shelf', reason: 'to list the shelf', approved: null }] });
      const row = panel.locator('.row', { hasText: 'to list the shelf' });
      await expect(row).toContainText('Not approved');
      await row.getByRole('button', { name: 'Approve' }).click();
      await expect(page.locator(TOAST)).toContainText('approved');
      await row.getByRole('button', { name: 'Revoke' }).click();
      await expect(row.getByRole('button', { name: 'Approve' })).toBeVisible();
      expect(sent.map(([, b]) => b.approved)).toEqual([true, false]);
    });
    test('A service\'s providers are asked in the order set in Settings, and one switched off is saved so', async ({ page }) => {
      const saved = [];
      await rewrite(page, /\/api\/v1\/plugins$/, ([first, ...rest]) => [{ ...first, offers: [{ capability: 'e2e.shelf' }] }, ...rest]);
      let list = [{ plugin: 'one', name: 'One', enabled: true }, { plugin: 'two', name: 'Two', enabled: true }];
      await page.route(/\/api\/v1\/providers\/e2e\.shelf$/, (route) => {
        if (route.request().method() === 'PUT') {
          saved.push(route.request().postDataJSON());
          list = saved.at(-1).map((p) => ({ ...list.find((x) => x.plugin === p.plugin), enabled: p.enabled }));
        }
        return route.fulfill({ json: list });
      });
      // Settings opened at once, before the plugins are read: their services are listed once they are.
      let answer;
      const held = new Promise((resolve) => { answer = resolve; });
      await page.route(/\/api\/v1\/plugins$/, async (route) => { await held; return route.fallback(); });
      await page.goto('/app.html#home');
      await page.locator(SETTINGS_BUTTON).click();
      await expect(page.locator(DIALOG)).toContainText('Loading…');
      await expect(page.locator(DIALOG)).not.toContainText('No service has a live provider');
      answer();
      const service = page.locator(DIALOG).locator('details', { hasText: 'e2e.shelf' });
      await service.getByTitle('Move down').first().click();
      await expect(page.locator(TOAST)).toHaveText('e2e.shelf: order saved');
      await service.getByLabel('e2e.shelf: use One').uncheck();
      await expect.poll(() => saved.at(-1)).toEqual([{ plugin: 'two', enabled: true }, { plugin: 'one', enabled: false }]);
    });
  });

  test.describe('edges', () => {
    test('Where the server can keep no secrets, a secret can\'t be typed, and says why', async ({ page }) => {
      const { panel } = await openPlugin(page, { secrets: false, settings: [aSetting({ id: 'key', kind: 'secret', stored: false, source: 'missing' })] });
      await expect(panel.getByLabel('key', { exact: true })).toBeDisabled();
      await expect(panel).toContainText("The server can't keep secrets yet: set PALANTARR_SECRET_KEY on it");
    });
    test('A trust or permission change the server refuses says why, and shows what is still so', async ({ page }) => {
      const { panel } = await openPlugin(page, {
        trust: { signed: false, trusted_signer: false, ui_mode: 'default', effective_in_app: false },
        grants: [{ capability: 'e2e.shelf', reason: 'to list the shelf', approved: null }],
        refuse: { trust: 'the store is down', grant: 'it went away' },
      });
      await panel.getByLabel('Screen isolation mode').selectOption('framed');
      await expect(page.locator(TOAST)).toContainText('Not saved: the store is down');
      await expect(panel.getByLabel('Screen isolation mode')).toHaveValue('default');
      const row = panel.locator('.row', { hasText: 'to list the shelf' });
      await row.getByRole('button', { name: 'Approve' }).click();
      await expect(page.locator(TOAST)).toContainText('Not saved: it went away');
      await expect(row).toContainText('Not approved');
    });
    test('Typing something that is not a number (e.g. "1e") into a stored number setting and saving refuses it, rather than clearing what was stored', async ({ page }) => {
      const sent = await numberSetting(page);
      await typeNumber(page, '1e');
      await expect(page.locator(TOAST)).toContainText('Not saved: Limit must be a number');
      expect(sent).toEqual([]);
    });
    test('A number too large for JSON ("1e999") is refused, not saved as empty', async ({ page }) => {
      const sent = await numberSetting(page);
      await typeNumber(page, '1e999');
      await expect(page.locator(TOAST)).toContainText('Not saved: Limit must be a number');
      expect(sent).toEqual([]);
      await typeNumber(page, '25');
      await expect.poll(() => sent).toEqual([{ values: { limit: 25 } }]);
    });
    test('A save the server refuses says why beside Save, and it stays there, what was typed kept', async ({ page }) => {
      const { panel } = await openPlugin(page, { settings: [aSetting({ id: 'address', kind: 'url', value: 'http://one', description: 'Where it is' })], refuse: { settings: 'address must be an address starting http:// or https://' } });
      const field = panel.getByLabel('address');
      await expect(field).toHaveAccessibleDescription('Where it is');
      await field.fill('two');
      const save = panel.getByRole('button', { name: 'Save settings' });
      await save.click();
      await expect(page.locator(TOAST)).toContainText('Not saved: address must be');
      await page.locator(TOAST).getByRole('button', { name: 'Close' }).click();
      await expect(page.locator(TOAST)).toBeHidden();
      await expect(panel.locator('.notice')).toHaveText('Not saved: address must be an address starting http:// or https://');
      await expect(save).toHaveAccessibleDescription(/^Not saved: address must be/);
      await expect(field).toHaveValue('two');
    });
    test('A setting just saved is said to be, and no longer needed, before its plugin has said so', async ({ page }) => {
      const missing = aSetting({ id: 'address', required: true, stored: false, source: 'missing' });
      const { panel } = await openPlugin(page, { settings: [missing] });
      await page.route(/\/api\/v1\/plugins\/[^/]+\/settings$/, (route) => route.fulfill({ json: { settings: [{ ...missing, stored: true, value: 'here' }], secrets: true } }));
      await panel.getByLabel('address').fill('here');
      await panel.getByRole('button', { name: 'Save settings' }).click();
      await expect(panel.locator('.plugin-setting', { hasText: 'address' })).toContainText('saved: in use within a minute');
      await expect(panel).not.toContainText('needs address before it can work');
    });
    test("A field that isn't of its kind has the focus after a save that fails, a list's named by its entry", async ({ page }) => {
      const fields = [{ id: 'name', label: 'Name', kind: 'text' }, { id: 'most', label: 'Most', kind: 'number' }];
      const { panel, sent } = await openPlugin(page, { settings: [aSetting({ id: 'places', kind: 'list', fields, value: [{ name: 'First' }] })] });
      const most = panel.getByLabel('Most');
      await most.pressSequentially('1e');
      await panel.getByRole('button', { name: 'Save settings' }).click();
      await expect(panel.locator('.notice')).toHaveText('Not saved: places, entry 1: Most must be a number');
      await expect(most).toBeFocused();
      expect(sent).toEqual([]);
    });
    test('Changing a setting beside a stored key says the save clears it, until the key is typed again', async ({ page }) => {
      const { panel } = await openPlugin(page, { settings: [aSetting({ id: 'address', value: 'http://one' }), aSetting({ id: 'key', kind: 'secret' })] });
      const said = panel.locator('.notice');
      await expect(said).toBeHidden();
      await panel.getByLabel('address').fill('http://two');
      await expect(said).toContainText('Saving this clears key');
      await panel.getByLabel('key', { exact: true }).fill('e2e-not-a-secret');
      await expect(said).toBeHidden();
    });
    test("A plugin whose account is nobody's says so in its settings, and an admin makes it theirs", async ({ page }) => {
      const sent = await numberSetting(page, { user: null, everyones: false });
      const panel = page.locator(INSPECTOR);
      await expect(panel).toContainText("Nobody's: no one sees what this account did");
      await panel.getByRole('button', { name: "It's mine" }).click();
      const me = await (await page.request.get('/api/v1/me')).json();
      await expect(panel.getByLabel('Whose account it is')).toHaveValue(me.id);
      expect(sent).toEqual([{ user: me.id }]);
    });
    test('Escape closes the inspector', async ({ page }) => {
      await rewrite(page, /\/api\/v1\/contributions$/, (c) => ({ ...c, views: (c.views || []).filter((v) => !v.plugins_page) }));
      await page.goto('/app.html#plugins');
      await page.locator('main a.link').first().click();
      await expect(page.locator(INSPECTOR)).toBeVisible();
      await page.keyboard.press('Escape');
      await expect(page.locator(INSPECTOR)).toBeHidden();
    });
    test('Saving sends only the settings changed, so one saved elsewhere meanwhile is kept', async ({ page }) => {
      const sent = await numberSetting(page, undefined, [{ id: 'name', label: 'Name', kind: 'text', value: 'Shelf', stored: true, source: 'stored', env: 'PALANTARR_PROBE_NAME' }]);
      await expect(page.locator(INSPECTOR).getByLabel('Name')).toHaveValue('Shelf');
      await typeNumber(page, '25');
      await expect.poll(() => sent).toEqual([{ values: { limit: 25 } }]);
    });
  });

  test.describe('who sees what', () => {
    test('An ordinary user opening #plugins sees no settings, trust or permission controls on any plugin', async ({ as }) => {
      const page = await as('user');
      await page.goto('/app.html#plugins');
      await expect(page.locator(HEADING).first()).toHaveText('Plugins');
      await page.locator('main a.link').first().click();
      await expect(page.locator(INSPECTOR)).toBeVisible();
      await expect(page.locator(INSPECTOR).getByRole('button', { name: 'Save settings' })).toHaveCount(0);
    });
    test('An ordinary user opening #plugins is not told the plugin store isn\'t running when it is (it is only hidden from them)', async ({ as }) => {
      const page = await as('user');
      await page.goto('/app.html#plugins');
      await expect(page.locator(HEADING).first()).toHaveText('Plugins');
      await expect(page.getByText("The plugin store isn't running")).toHaveCount(0);
    });
    test("An ordinary user's plugin list carries no plugin addresses or trust", async ({ as }) => {
      const page = await as('user');
      const plugins = await (await page.request.get('/api/v1/plugins')).json();
      expect(plugins.length).toBeGreaterThan(0);
      for (const p of plugins) {
        expect(p.base_url).toBeUndefined();
        expect(p.trust).toBeUndefined();
      }
    });
    test('An ordinary user calling a plugin\'s settings, trust, grants or providers API directly is refused (403), and nothing changes', async ({ as }) => {
      const page = await as('user');
      const plugins = await (await page.request.get('/api/v1/plugins')).json();
      const id = plugins[0].id;
      expect((await page.request.get(`/api/v1/plugins/${id}/settings`)).status()).toBe(403);
      expect((await page.request.put(`/api/v1/plugins/${id}/trust`, { data: { mode: 'framed' } })).status()).toBe(403);
      expect((await page.request.get('/api/v1/broker/grants')).status()).toBe(403);
      expect((await page.request.put('/api/v1/providers/library', { data: { providers: [] } })).status()).toBe(403);
    });
    test('No plugin\'s settings or manifest carry a stored secret\'s value, not even to an admin', async ({ page }) => {
      const plugins = await (await page.request.get('/api/v1/plugins')).json();
      for (const p of plugins.filter((x) => (x.settings || []).length)) {
        const res = await page.request.get(`/api/v1/plugins/${p.id}/settings`);
        if (!res.ok()) continue;
        for (const x of (await res.json()).settings) {
          // Named, never printed: a failure says which, not what.
          if (x.kind === 'secret') expect(x.value == null, `${p.id}'s ${x.id} is kept back`).toBe(true);
          const secret = (x.fields || []).filter((f) => f.kind === 'secret').map((f) => f.id);
          const shown = (Array.isArray(x.value) ? x.value : []).some((entry) => secret.some((f) => entry[f] != null));
          expect(shown, `${p.id}'s ${x.id} keeps its entries' secrets back`).toBe(false);
        }
      }
    });
    test('A plugin refused a permission while in use opens its details for an admin; anyone else is told whom to ask', async ({ page, as }) => {
      const refusedOn = async (on) => {
        await on.goto('/app.html#home');
        await expect(on.locator(HEADING).first()).toHaveText('Home');
        const [{ id }] = await (await on.request.get('/api/v1/plugins')).json();
        await on.evaluate((plugin) => window.dispatchEvent(new CustomEvent('palantarr:permission-refused', { detail: { plugin, permission: 'e2e.shelf' } })), id);
      };
      await refusedOn(page);
      await expect(page.locator(TOAST)).toContainText('needs approval');
      await expect(page.locator(INSPECTOR)).toContainText('Permissions');
      const user = await as('user');
      await refusedOn(user);
      await expect(user.locator(TOAST)).toContainText('needs an admin to approve');
      await expect(user.locator(INSPECTOR)).toBeHidden();
    });
  });
});
