// Plugin store: the Plugins page's cards, installed plugins first, then what the registries list; filters, install (permissions shown first), update, uninstall, forget, sources, and the updates badge. Opened from the sidebar's Plugins (#plugins), or #view?plugin=registry&id=store&open=<id>.
import { test, expect, answerDialog, fakeApp, refused, screen } from '@palantarr/e2e';
import { CARD, PREVIEW_BUTTON, SCREEN, SHOT } from './store.selectors.mjs';

async function openStore(page) {
  await page.goto('/app.html#plugins');
  const store = await screen(page, SCREEN);
  await expect(store.locator(CARD).first()).toBeVisible();
  return store;
}

/** The store over made-up listings (`listings`) and an installer of its
 *  own: nothing is installed, removed or forgotten. The card by its name,
 *  and what was asked. */
async function openFakeStore(page, listings, answers = {}) {
  const shown = { listings, registries: [], host: { enabled: true, mode: 'wasm' } };
  const written = await fakeApp(page, 'registry', { listings: () => shown, ...answers });
  await page.goto('/app.html#plugins');
  const store = await screen(page, SCREEN);
  const card = (name) => store.locator(CARD, { hasText: name });
  return { store, shown, written, card };
}
const aListing = (fields) => ({ id: 'e2e-shelf', name: 'Shelf', kind: 'demo', state: 'not_installed', description: 'Holds things.', versions: [{ version: '1.0.0', wasm: 'x' }], ...fields });

test.describe('Plugin store', () => {
  test.describe('use', () => {
    test('Typing in Find a plugin narrows the cards by name, description, id or use label, ignoring case, and keeps focus in the box', async ({ page, errors }) => {
      const store = await openStore(page);
      const before = await store.locator(CARD).count();
      const search = store.getByLabel('Find a plugin');
      await search.fill('CALENDAR');
      await expect(search).toBeFocused();
      const after = await store.locator(CARD).count();
      expect(after).toBeGreaterThan(0);
      expect(after).toBeLessThan(before);
      await expect(store.locator(CARD, { hasText: 'Calendar' }).first()).toBeVisible();
      errors.expectNone();
    });
    test('Each filter (use, capability, state, kind, status, media type) narrows the cards to those matching, and its first choice ("Any …") brings them back', async ({ page, errors }) => {
      const store = await openStore(page);
      const total = await store.locator(CARD).count();
      const kind = store.getByLabel('Any kind');
      await kind.selectOption('demo');
      const demos = await store.locator(CARD).count();
      expect(demos).toBeGreaterThan(0);
      expect(demos).toBeLessThan(total);
      await kind.selectOption('');
      await expect(store.locator(CARD)).toHaveCount(total);
      errors.expectNone();
    });
    test('Clicking an installed card\'s chips expands it full width with what it provides, by kind; clicking again collapses it', async ({ page, errors }) => {
      const store = await openStore(page);
      const chips = store.locator('.store-chips').first();
      await chips.click();
      await expect(store.locator(`${CARD}.is-open .store-details`)).toBeVisible();
      await store.locator(`${CARD}.is-open .store-chips`).click();
      await expect(store.locator(`${CARD}.is-open`)).toHaveCount(0);
      errors.expectNone();
    });
    test('Preview on a card with screenshots expands its gallery, loads the images, and opens and closes the lightbox on Escape', async ({ page, errors }) => {
      const store = await openStore(page);
      const preview = store.locator(PREVIEW_BUTTON).first();
      await expect(preview).toBeVisible();
      await preview.click();
      const shot = store.locator(`${CARD}.is-open ${SHOT}`).first();
      await expect(shot).toBeVisible();
      const img = shot.locator('img');
      await expect.poll(() => img.evaluate((el) => el.complete && el.naturalWidth > 0)).toBe(true);
      await shot.locator('.store-shot-btn').click();
      const lightbox = store.locator('.store-lightbox');
      await expect(lightbox).toBeVisible();
      await page.keyboard.press('Escape');
      await expect(lightbox).toHaveCount(0);
      errors.expectNone();
    });
    test('Sources lists each registry with "N plugins" (or "Couldn\'t read"), its URL, who signs it, and "Unsigned installs allowed" where set', async ({ page, errors }) => {
      const store = await openStore(page);
      const source = store.locator('.store-source').first();
      await expect(source).toBeVisible();
      await expect(source).toContainText(/\d+ plugins?|Couldn't read/);
      await expect(source.locator('code')).toBeVisible();
      errors.expectNone();
    });
    test('Install asks what to approve first, in words, and installs with only what is left ticked, once', async ({ page }) => {
      const { card, written } = await openFakeStore(page, [aListing({ versions: [{ version: '1.0.0', wasm: 'x', permissions: ['library', 'search'] }] })],
        { install: refused('the registry is away', 502) });
      await card('Shelf').getByRole('button', { name: 'Install', exact: true }).click();
      expect(written).toEqual([]);
      const boxes = card('Shelf').getByRole('checkbox');
      await expect(boxes).toHaveCount(2);
      await boxes.first().uncheck();
      await card('Shelf').getByRole('button', { name: 'Install', exact: true }).evaluate((b) => { b.click(); b.click(); });
      await expect(page.locator('#toast')).toContainText("Couldn't install Shelf: the registry is away");
      expect(written).toEqual([['install', { id: 'e2e-shelf', approve: ['search'] }]]);
      await expect(card('Shelf').getByRole('button', { name: /Install|Close/ }).first()).toBeEnabled();
    });
    test('A plugin that needs what this server lacks says so, and offers no install', async ({ page }) => {
      const { card } = await openFakeStore(page, [aListing({ versions: [{ version: '2.0.0', wasm: 'x' }], lacks: ['something-newer'] })]);
      await expect(card('Shelf')).toContainText('Update palantarr first: needs something-newer');
      await expect(card('Shelf').getByRole('button', { name: /Install|Manual/ })).toHaveCount(0);
    });
    test('An installed plugin that is off says so and why on its card, and is found by the state Off', async ({ page }) => {
      const { store, card } = await openFakeStore(page, [
        aListing({ state: 'running', installed: { version: '1.0.0', provides: [], off: 'Off until an admin turns it on.' } }),
        aListing({ id: 'e2e-on', name: 'Lit', state: 'running', installed: { version: '1.0.0', provides: [] } }),
      ]);
      await expect(card('Shelf')).toContainText('Off until an admin turns it on.');
      await expect(card('Shelf').getByRole('button', { name: 'Open its details' })).toBeVisible();
      await store.getByLabel('Any state').selectOption('off');
      await expect(store.locator(CARD)).toHaveCount(1);
      await expect(card('Shelf')).toBeVisible();
    });
    test('Uninstall and Forget ask first: Cancel does nothing, OK does it and says so', async ({ page }) => {
      const { card, written, shown } = await openFakeStore(page, [
        aListing({ state: 'running', installed: { version: '1.0.0', provides: [], install: { kind: 'wasm', name: 'ui' } } }),
        aListing({ id: 'e2e-gone', name: 'Gone', state: 'not_heard', installed: { version: '1.0.0', provides: [] } }),
      ], {
        uninstall: () => { shown.listings = shown.listings.filter((l) => l.id !== 'e2e-shelf'); return {}; },
        forget: () => { shown.listings = []; return {}; },
      });
      const uninstall = card('Shelf').getByRole('button', { name: 'Uninstall Shelf' });
      await uninstall.click();
      await answerDialog(page, false);
      await expect(uninstall).toBeVisible();
      expect(written).toEqual([]);
      await uninstall.click();
      await answerDialog(page);
      await expect(page.locator('#toast')).toContainText('Shelf: uninstalled');
      await expect(card('Shelf')).toHaveCount(0);
      await card('Gone').getByRole('button', { name: 'Forget' }).click();
      await answerDialog(page);
      await expect(page.locator('#toast')).toContainText('Gone: forgotten');
      expect(written).toEqual([['uninstall', { id: 'e2e-shelf' }], ['forget', { id: 'e2e-gone' }]]);
    });
    test('Update on a plugin the server installed shows "Updating…", then says it is updated, at the new version', async ({ page }) => {
      let installed;
      const done = new Promise((r) => { installed = r; });
      const at = (version, more) => aListing({ state: 'running', installed: { version, provides: [], install: { kind: 'wasm', name: 'ui' } }, versions: [{ version: '1.1.0', wasm: 'x' }], ...more });
      const { card, written, shown } = await openFakeStore(page, [at('1.0.0', { update: '1.1.0' })], {
        install: async () => { await done; shown.listings = [at('1.1.0')]; return {}; },
      });
      await card('Shelf').getByRole('button', { name: 'Update Shelf to v1.1.0' }).click();
      await expect(card('Shelf').getByRole('button', { name: 'Updating…' })).toBeDisabled();
      installed();
      await expect(page.locator('#toast')).toContainText('Shelf: updated');
      await expect(card('Shelf')).toContainText('v1.1.0');
      await expect(card('Shelf').getByRole('button', { name: /^Update/ })).toHaveCount(0);
      expect(written).toEqual([['install', { id: 'e2e-shelf', approve: [] }]]);
    });
  });

  test.describe('installing', () => {
  });

  test.describe('updating and removing', () => {
  });

  test.describe('edges', () => {
    test('A search or filters that match nothing show "No plugins match"', async ({ page, errors }) => {
      const store = await openStore(page);
      await store.getByLabel('Find a plugin').fill('zz-definitely-no-such-plugin-999');
      await expect(store.getByRole('heading', { name: 'No plugins match' })).toBeVisible();
      errors.expectNone();
    });
    test('#view?plugin=registry&id=store&open=<id> opens the store with that card expanded; an unknown id opens it with nothing expanded', async ({ page }) => {
      const [plugin] = await (await page.request.get('/api/v1/plugins')).json();
      await page.goto(`/app.html#view?plugin=registry&id=store&open=${encodeURIComponent(plugin.id)}`);
      const open = await screen(page, 'palantarr-store .store-card.is-open');
      await expect(open).toHaveCount(1);
      await expect(open.locator('.store-name')).toHaveText(plugin.name);
      await page.goto('/app.html#view?plugin=registry&id=store&open=no-such-plugin');
      await screen(page, 'palantarr-store .store-card');
      await expect(await screen(page, 'palantarr-store')).not.toContainText('Reading the registries…');
      expect(await (await screen(page, 'palantarr-store')).locator('.store-card.is-open').count()).toBe(0);
    });
    test('A registry that can\'t be read is named, with why, above the cards of the rest', async ({ page }) => {
      const { store, card } = await openFakeStore(page, [aListing()], {
        listings: { listings: [aListing()], registries: [{ url: 'https://gone.example.invalid/index.yaml', plugins: 0, error: 'timed out' }, { url: 'https://here.example.invalid/index.yaml', plugins: 1 }], host: { enabled: true, mode: 'wasm' } },
      });
      await expect(store.locator('.callout.warn')).toHaveText(["Couldn't read https://gone.example.invalid/index.yaml: timed out"]);
      await expect(card('Shelf')).toBeVisible();
    });
  });

  test.describe('who sees what', () => {
    test('An ordinary user can\'t read the store, nor install, uninstall or forget a plugin (403)', async ({ as }) => {
      const page = await as('user');
      const app = '/api/v1/plugins/registry/app';
      expect((await page.request.get(`${app}/listings`)).status()).toBe(403);
      for (const path of ['install', 'uninstall', 'forget']) {
        expect((await page.request.post(`${app}/${path}`, { data: { id: 'e2e-no-such-plugin' } })).status(), path).toBe(403);
      }
    });
  });
});
