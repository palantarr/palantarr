// The films' manager back: what waited is approved, and sent once.
import { answers, RADARR } from './managers.mjs';
import { approve, expect, nowExpecting, searchToAsk, test, titleOf } from './steps.mjs';

test('the film that waited is approved', async ({ admin }) => {
  await expect.poll(() => answers(RADARR), { message: 'Radarr', timeout: 120_000 }).toBe(true);
  await approve(admin, titleOf('tears'));
  await nowExpecting('tears');
});

// The first search after it's back can still say it didn't answer: the
// server asks a plugin that failed again behind the next call, not before it.
test('a search finds films to ask for again', async ({ viewer }) => {
  const { type, title, year } = titleOf('cosmos');
  await expect(async () => {
    const view = await searchToAsk(viewer, type, title);
    await expect(view.locator('.rq-row', { hasText: title }).filter({ hasText: String(year) })).not.toHaveCount(0, { timeout: 10_000 });
  }).toPass({ timeout: 90_000 });
});
