// Following a tag: Follow beside a tag a screen shows (the tag.action fill,
// here beside a tag in the inspector, which the shell draws), in a mode the
// user picks; the tag on Requests' Following tab, its mode changed there,
// and unfollowed. (A library's search chips carry it too, when the library
// runs in the app: a framed screen has no slots.)
import { test, expect, needsPlugin, openItem, openView, screen } from '@palantarr/e2e';
import { APP, FOLLOW_TAG, ROW, SCREEN } from './requests.selectors.mjs';

/** A tags field, as a media type declares one. */
const GENRE = { id: 'genre', label: 'Genres', kind: 'tags', filter: true, sort: true, group: true };
/** A media type of the test's own, declaring `genre`. */
const ZINE = { id: 'e2e-zine', name: 'Zines', fields: [GENRE] };

/** Opens a zine tagged `genre:<value>` in the inspector: its panel. */
async function itemTagged(page, value) {
  await page.route(/\/api\/v1\/media-types$/, async (route) => {
    const types = await (await route.fetch()).json();
    await route.fulfill({ json: [...types, ZINE] });
  });
  return openItem(page, { plugin: 'e2e-zines', id: 'z1', media_type: ZINE.id, title: 'Followed Zine', fields: { genre: [value] } });
}

/** The user's tag follow of `genre:<value>`, as the plugin keeps it, if any. */
async function kept(page, value) {
  const res = await page.request.get(`${APP}/follows`);
  expect(res.ok(), await res.text()).toBe(true);
  return ((await res.json()).tags || []).find((t) => t.prefix === 'genre' && t.value === value);
}

test.describe('Following a tag', () => {
  test.beforeEach(async ({ page }) => {
    await needsPlugin(page, 'palantarr-requests');
  });

  test('A tag followed from the inspector in a mode is on the Following tab, its mode changed there, and unfollowed', async ({ page }) => {
    // Its own tag, so runs and other specs don't meet.
    const value = `E2E Follow ${Date.now()}`;
    const name = `genre: ${value}`;
    try {
      await itemTagged(page, value);
      const follow = await screen(page, FOLLOW_TAG);
      await follow.getByRole('button', { name: 'Follow', exact: true }).click();
      await follow.getByRole('button', { name: 'Notify me', exact: true }).click();
      await expect(follow.getByRole('button', { name: 'Following: Notify me' })).toBeVisible();
      expect((await kept(page, value)).mode).toBe('notify');

      await openView(page, 'palantarr-requests', 'requests');
      const view = await screen(page, SCREEN);
      await view.getByRole('button', { name: /^Following/ }).click();
      const row = view.locator(ROW, { hasText: name });
      await expect(row).toBeVisible();
      const mode = view.getByRole('combobox', { name: `How you follow ${name}` });
      await expect(mode).toHaveValue('notify');
      await mode.selectOption('show');
      await expect(page.getByText(`${name}: Just show me`)).toBeVisible();
      await expect(mode).toBeEnabled();
      expect((await kept(page, value)).mode).toBe('show');

      await view.getByRole('button', { name: `Unfollow ${name}` }).click();
      await expect(row).toHaveCount(0);
      expect(await kept(page, value)).toBeUndefined();
    } finally {
      const left = await kept(page, value).catch(() => null);
      if (left) await page.request.post(`${APP}/tags/unfollow`, { data: { key: left.key } });
    }
  });
});
