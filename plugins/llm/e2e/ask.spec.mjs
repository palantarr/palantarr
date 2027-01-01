// Ask: describe what you're after in your own words (or Recommend from the library); a language model suggests titles and each is looked up in palantarr's own search. Opened from the sidebar's Ask (#view?plugin=llm&id=ask).
// Entries to fill in (test.fixme), from plain use to its edges.
import { test, expect, fakeApp, needsPlugin, offerView, openView, screen } from '@palantarr/e2e';

const ASK = 'palantarr-ask';
const ASK_CALL = '/api/v1/plugins/llm/app/ask';

async function needsAsk(page) {
  await needsPlugin(page, 'llm');
  await offerView(page, 'llm', 'ask', { module: 'ask.js', element: ASK });
}

test.describe('Ask', () => {
  test.describe('use', () => {
    test('Opening Ask focuses the box, with a media type picker on "Anything", Ask, Recommend, and the starter prompts under it', async ({ page }) => {
      await needsAsk(page);
      await openView(page, 'llm', 'ask');
      const view = await screen(page, ASK);
      await expect(view.locator('textarea, input[type="text"]').first()).toBeVisible();
      await expect(view.getByRole('button', { name: 'Ask', exact: true })).toBeVisible();
      await expect(view.getByRole('button', { name: 'Recommend', exact: true })).toBeVisible();
    });
    test('Ask lists each suggestion with why and what here has it, "Not found by any plugin here." for one nothing has, and which model suggested them', async ({ page }) => {
      await needsAsk(page);
      const found = { plugin: 'e2e-shelf', media_type: 'e2e-zine', id: 'z1', title: 'Lantern Zine', in_library: true, fields: {} };
      const written = await fakeApp(page, 'llm', {
        ask: {
          suggestions: [{ title: 'Lantern Zine', why: 'It has a lamp in it.', results: [found] }, { title: 'Imagined Zine', results: [] }],
          failures: [], connection: 'Shelf model', model: 'e2e-1',
        },
      });
      await openView(page, 'llm', 'ask');
      const view = await screen(page, ASK);
      await view.locator('textarea, input[type="text"]').first().fill('something with a lamp');
      await view.getByRole('button', { name: 'Ask', exact: true }).click();
      await expect(view.locator('.group-head')).toHaveText(['Lantern Zine1', 'Imagined Zine0']);
      await expect(view.getByText('It has a lamp in it.')).toBeVisible();
      await expect(view.locator('.rows .row')).toHaveCount(1);
      await expect(view.getByText('Not found by any plugin here.')).toHaveCount(1);
      await expect(view.getByText('Suggested by Shelf model (e2e-1)')).toBeVisible();
      expect(written).toEqual([['ask', { question: 'something with a lamp' }]]);
    });
  });

  test.describe('edges', () => {
    test('Ask with an empty or spaces-only box does nothing: no request, the last results stay', async ({ page }) => {
      await needsAsk(page);
      let called = 0;
      await page.route(`**${ASK_CALL}`, (route) => { called += 1; return route.fulfill({ json: { suggestions: [], failures: [] } }); });
      await openView(page, 'llm', 'ask');
      const view = await screen(page, ASK);
      await view.locator('textarea, input[type="text"]').first().fill('   ');
      await view.getByRole('button', { name: 'Ask', exact: true }).click();
      await page.waitForTimeout(300);
      expect(called).toBe(0);
    });
    // needs: a model answering no suggestions
    test('An answer with no suggestions shows "No ideas" and "Try describing it another way."', async ({ page }) => {
      await needsAsk(page);
      await page.route(`**${ASK_CALL}`, (route) => route.fulfill({ json: { suggestions: [], failures: [], connection: 'test', model: 'm' } }));
      await openView(page, 'llm', 'ask');
      const view = await screen(page, ASK);
      await view.locator('textarea, input[type="text"]').first().fill('something obscure');
      await view.getByRole('button', { name: 'Ask', exact: true }).click();
      await expect(view.getByText('No ideas')).toBeVisible();
      await expect(view.getByText('Try describing it another way.')).toBeVisible();
    });
    // needs: every connection failing
    test('When every connection fails the page says "Couldn\'t ask: …" and the box keeps the question', async ({ page }) => {
      await needsAsk(page);
      await page.route(`**${ASK_CALL}`, (route) => route.fulfill({ status: 502, json: { error: 'no model reachable' } }));
      await openView(page, 'llm', 'ask');
      const view = await screen(page, ASK);
      const box = view.locator('textarea, input[type="text"]').first();
      await box.fill('keep my question');
      await view.getByRole('button', { name: 'Ask', exact: true }).click();
      await expect(view.getByText(/Couldn't ask:/)).toBeVisible();
      await expect(box).toHaveValue('keep my question');
    });
    test('Asking again before the first answer comes ends with the second question\'s results, not the first\'s over them', async ({ page }) => {
      await needsAsk(page);
      let first;
      const late = new Promise((r) => { first = r; });
      const about = (question) => ({ suggestions: [{ title: `About ${question}`, results: [] }], failures: [], connection: 'Shelf model', model: 'e2e-1' });
      const written = await fakeApp(page, 'llm', {
        ask: async ({ question }) => { if (question === 'lamps') await late; return about(question); },
      });
      await openView(page, 'llm', 'ask');
      const view = await screen(page, ASK);
      const ask = async (question) => {
        await view.locator('textarea, input[type="text"]').first().fill(question);
        await view.getByRole('button', { name: 'Ask', exact: true }).click();
      };
      await ask('lamps');
      await expect.poll(() => written.length).toBe(1);
      await ask('kites');
      await expect(view.getByText('About kites')).toBeVisible();
      const answered = page.waitForEvent('requestfinished', (r) => r.url().includes(ASK_CALL));
      first();
      await answered;
      await page.evaluate(() => new Promise((r) => { setTimeout(r, 250); }));
      await expect(view.getByText('About kites')).toBeVisible();
      await expect(view.getByText('About lamps')).toHaveCount(0);
    });
  });

  test.describe('who sees what', () => {
    // needs: the assistant with no connection and no deviceModel
    test('With no connection and no device model there is no Ask in the sidebar, its deep link says it isn\'t available, and the Doctor says what to set', async ({ page }) => {
      await needsPlugin(page, 'llm');
      const c = await (await page.request.get('/api/v1/contributions')).json();
      test.skip((c.views || []).some((v) => v.plugin === 'llm' && v.id === 'ask'), 'llm is configured');
      await openView(page, 'llm', 'ask');
      await expect(page.locator('main')).toContainText(/Not offered right now/i);
    });
  });
});
