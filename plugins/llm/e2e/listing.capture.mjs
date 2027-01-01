// The listing's picture: a question answered by a made-up model, each title
// it names looked up in the demo's shelf.
// Beside: demo-books
import { expect } from '@playwright/test';
import { openView, screen } from '@palantarr/e2e';
import { listing } from '@palantarr/e2e/listing';

const PICKED = {
  Emma: 'Long, warm, and easy to put down and come back to.',
  'Pride and Prejudice': 'Quick to like, and kinder than it first seems.',
  "Alice's Adventures in Wonderland": 'Short and odd, for when the rain lets up.',
};
const queries = Object.entries(PICKED).map(([title, why]) => ({ title, media_type: 'book', why }));

listing('llm', {
  settings: (upstream) => ({ connections: [{ name: 'Home model', kind: 'openai', baseUrl: `${upstream}/v1`, model: 'made-up', enabled: true }] }),
  answers: {
    'POST /v1/chat/completions': { choices: [{ message: { role: 'assistant', content: JSON.stringify({ queries }) } }], usage: { total_tokens: 420 } },
    'GET /v1/models': { data: [{ id: 'made-up' }] },
  },
}, async ({ page, home, shoot }) => {
  await expect(async () => {
    await home();
    await openView(page, 'llm', 'ask');
    const view = await screen(page, 'palantarr-ask');
    await view.locator('textarea, input[type="text"]').first().fill('A slow, kind novel for a rainy weekend');
    await view.getByRole('button', { name: 'Ask', exact: true }).click();
    await expect(view).toContainText(PICKED.Emma, { timeout: 10_000 });
  }).toPass({ timeout: 120_000 });
  await shoot('llm-ask');
});
