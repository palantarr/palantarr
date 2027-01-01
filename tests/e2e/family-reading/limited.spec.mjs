// What the admin's age limit hides from whoever isn't one, everywhere they
// might come across it, on their phone.
import { openLibrary, IN_LIBRARY } from '../android/steps.mjs';
import { PALETTE, PALETTE_EMPTY, PALETTE_INPUT, SEARCH_BUTTON } from '../specs/shell.selectors.mjs';
import { answer, expect, library, searchToAsk, test, told, typeOf } from './steps.mjs';
import { BOOKS, COMICS, FOR_ADULTS } from './titles.mjs';

/** All `page` says, its plugins' frames too. */
const saidOn = async (page) => (await Promise.all(page.frames().map((f) => f.locator('body').innerText().catch(() => '')))).join('\n');

/** The admin's rows of what's for adults. */
const rowsFor = async (admin) => (await library(admin)).rows.filter((r) => FOR_ADULTS.some((t) => t.title === r.title));

test('the library lists none of it', async ({ phone }) => {
  for (const title of FOR_ADULTS) {
    const shown = await openLibrary(phone, typeOf(title));
    await expect(shown.locator(IN_LIBRARY, { hasText: title.title })).toHaveCount(0);
  }
});

for (const title of FOR_ADULTS) {
  test(`searching finds no ${title.title}`, async ({ admin, phone }) => {
    const search = async (page) => (await answer(page, `search?q=${encodeURIComponent(title.title)}`)).results.filter((r) => r.title.includes(title.title));
    expect(await search(admin), "the admin's").not.toEqual([]);
    await phone.getByRole('button', { name: 'Navigation' }).tap();
    await phone.locator(SEARCH_BUTTON).tap();
    await phone.locator(PALETTE_INPUT).fill(title.title);
    await expect(phone.locator(PALETTE_EMPTY)).toBeVisible();
    await expect(phone.locator(PALETTE)).not.toContainText(new RegExp(`${title.title}(?!”|")`));
  });
}

test('Home shows none of it', async ({ admin, phone }) => {
  await admin.goto('/app.html#home');
  await expect.poll(() => saidOn(admin), { message: "the admin's Home" }).toContain(BOOKS.viewpoint.title);
  await phone.goto('/app.html#home');
  await expect.poll(() => saidOn(phone), { message: 'what may be shown' }).toContain(BOOKS.screw.title);
  await expect.poll(() => saidOn(phone), { message: 'all of it, loaded' }).not.toContain('Loading');
  const home = await saidOn(phone);
  for (const { title } of FOR_ADULTS) expect(home).not.toContain(title);
});

test('a link to it opens nothing, and its files are refused', async ({ admin, phone }) => {
  const rows = await rowsFor(admin);
  expect(rows).toHaveLength(FOR_ADULTS.length);
  for (const { plugin, media_type: type, id, title } of rows) {
    const item = [plugin, type, id].map(encodeURIComponent).join('/');
    const { assets } = await answer(admin, `downloads/${item}/assets`);
    expect(assets.length, `${title}'s files, the admin's`).toBeGreaterThan(0);
    await phone.goto('/app.html#home');
    await phone.goto(`/app.html#view?${new URLSearchParams({ plugin: 'library', id: 'library', type, open: `${plugin}:${type}:${id}` })}`);
    await told(phone, "isn't in the library");
    for (const [method, path] of [['GET', 'assets'], ['GET', `file/${encodeURIComponent(assets[0].id)}`], ['GET', `keep/${encodeURIComponent(assets[0].id)}`], ['POST', `grant/${encodeURIComponent(assets[0].id)}`]]) {
      const got = await phone.request.fetch(`/api/v1/downloads/${item}/${path}`, { method });
      expect([403, 404], `${title}: ${path}`).toContain(got.status());
    }
  }
});

test("it can't be asked for, and asking is refused", async ({ admin, phone }) => {
  const { harbour } = COMICS;
  // There to be found: the admin finds it.
  await expect((await searchToAsk(admin, 'Comics', harbour.title)).locator('.rq-row', { hasText: harbour.title })).not.toHaveCount(0);
  const view = await searchToAsk(phone, 'Comics', harbour.title);
  await expect(view.locator('.rq-results')).not.toContainText('Searching');
  await expect(view.locator('.rq-row', { hasText: harbour.title })).toHaveCount(0);
  // As it's held, and as the catalogue has it.
  const catalogued = { plugin: 'palantarr-comics', media_type: 'comic', id: harbour.id, title: harbour.title };
  for (const { plugin, media_type, id, title } of [...await rowsFor(admin), catalogued]) {
    const asked = await phone.request.post('/api/v1/plugins/palantarr-requests/app/requests', { data: { plugin, media_type, item_id: id, title } });
    expect(asked.ok(), `${title}, asked for`).toBe(false);
  }
});
