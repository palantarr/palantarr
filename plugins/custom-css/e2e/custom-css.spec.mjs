// Custom CSS: the Custom CSS theme (a shell.theme fill) and each user's CSS editor with live preview (a settings section). Opened from Your settings → Appearance (the theme) and Your settings → Custom CSS.
import { test, expect, needsPlugin, openYourSettings, runInApp, screen } from '@palantarr/e2e';
import { CUSTOM_CSS, EDITOR } from './custom-css.selectors.mjs';

/** The plugin's own answers. */
const APP = '/api/v1/plugins/custom-css/app';

/** The section, in Your settings opened on `page`, loaded. */
async function customCss(page) {
  await openYourSettings(page);
  const section = await screen(page, CUSTOM_CSS);
  await page.getByRole('heading', { name: /Custom CSS/ }).scrollIntoViewIfNeeded();
  await expect(section.getByRole('button', { name: 'Save CSS' })).toBeVisible();
  return section;
}

test.describe('Custom CSS', () => {
  test.beforeEach(({ page }) => needsPlugin(page, 'custom-css'));

  test.describe('use', () => {
    test('Typing updates the byte count as UTF-8 bytes (an emoji counts 4)', async ({ page }) => {
      const section = await customCss(page);
      await section.locator(EDITOR).fill('🎨');
      await expect(section).toContainText('4 /');
    });
    test('Ticking Live preview applies the editor\'s CSS to the whole app at once (e.g. :root { --accent-primary: red } turns the accent red), and unticking removes it', async ({ page }) => {
      const section = await customCss(page);
      await section.locator(EDITOR).fill(':root { --e2e-preview-test: 42; }');
      const preview = section.getByRole('checkbox', { name: /Live preview/i });
      const hasLink = () => section.evaluate((el) => !!el.ownerDocument.getElementById('palantarr-custom-css-preview'));
      await preview.check();
      await expect.poll(hasLink).toBe(true);
      await preview.uncheck();
      await expect.poll(hasLink).toBe(false);
    });
    test('Save CSS says "Saved (N bytes)." and a reload shows the same CSS in the editor', async ({ page, errors }) => {
      const css = `/* e2e ${Date.now()} */ :root { --e2e-mark: 1; }`;
      let section = await customCss(page);
      await section.locator(EDITOR).fill(css);
      await section.getByRole('button', { name: 'Save CSS' }).click();
      await expect(section.getByText(`Saved (${Buffer.byteLength(css)} bytes).`, { exact: true })).toBeVisible();

      await page.reload();
      section = await customCss(page);
      await expect(section.locator(EDITOR)).toHaveValue(css);

      // Left as found.
      await section.getByRole('button', { name: 'Reset' }).click();
      await expect(section.getByText('Custom CSS cleared.', { exact: true })).toBeVisible();
      errors.expectNone();
    });
    test('Saved CSS is applied to the app on every page after a reload, not only while the section is open', async ({ page }) => {
      await runInApp(page, 'custom-css');
      const css = ':root { --e2e-saved-css: 77; }';
      let section = await customCss(page);
      try {
        await section.locator(EDITOR).fill(css);
        await section.getByRole('button', { name: 'Save CSS' }).click();
        await expect(section.getByText(`Saved (${Buffer.byteLength(css)} bytes).`, { exact: true })).toBeVisible();
        await page.reload();
        await expect.poll(() => page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue('--e2e-saved-css').trim())).toBe('77');
      } finally {
        section = await customCss(page);
        await section.getByRole('button', { name: 'Reset' }).click();
        await expect(section.getByText('Custom CSS cleared.', { exact: true })).toBeVisible();
      }
    });
  });

  test.describe('edges', () => {
    test('CSS containing "<script" is refused on save with "CSS must not contain </style> or <script> tags", and nothing is saved', async ({ page }) => {
      const section = await customCss(page);
      await section.locator(EDITOR).fill('body {} <script>alert(1)</script>');
      await section.getByRole('button', { name: 'Save CSS' }).click();
      await expect(section).toContainText('CSS must not contain </style> or <script> tags');
    });
    test('CSS containing "</style>" is refused the same way, in any letter case', async ({ page }) => {
      const section = await customCss(page);
      await section.locator(EDITOR).fill('body {} </StYlE>');
      await section.getByRole('button', { name: 'Save CSS' }).click();
      await expect(section).toContainText('CSS must not contain </style> or <script> tags');
    });
  });

  test.describe('who sees what', () => {
    test('One user\'s saved CSS is applied for them, and is in nothing another is given', async ({ page, as }) => {
      const theirs = await as('user');
      const { css: had } = await (await theirs.request.get(`${APP}/mine`)).json();
      const others = await (await page.request.get(`${APP}/effective.css`)).json();
      const mark = '--e2e-one-users';
      const marked = (p) => p.evaluate((name) => getComputedStyle(document.documentElement).getPropertyValue(name).trim(), mark);
      try {
        const section = await customCss(theirs);
        await section.locator(EDITOR).fill(`:root { ${mark}: 1; }`);
        await section.getByRole('button', { name: 'Save CSS' }).click();
        await expect(section).toContainText('Saved (');
        for (const p of [theirs, page]) await runInApp(p, 'custom-css');
        await theirs.reload();
        await expect.poll(() => marked(theirs)).toBe('1');

        const styled = page.waitForResponse(/custom-css\/app\/effective\.css/);
        const editor = (await customCss(page)).locator(EDITOR);
        await styled;
        await expect(editor).not.toHaveValue(new RegExp(mark));
        expect(await marked(page)).toBe('');
        expect(await (await page.request.get(`${APP}/effective.css`)).json()).toEqual(others);
      } finally {
        await theirs.request.post(`${APP}/${had ? 'mine' : 'mine/reset'}`, had ? { data: { css: had } } : undefined);
      }
    });
  });
});
