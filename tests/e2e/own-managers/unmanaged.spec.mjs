// The films' manager gone: whoever asks and whoever approves are told so,
// what was asked for waits, and what's in the library plays on.
import { TOAST } from '../specs/shell.selectors.mjs';
import { clickApprove, expect, listedWithout, searchToAsk, statusShown, test, titleOf, watch } from './steps.mjs';

const [waiting, wanted] = [titleOf('tears'), titleOf('cosmos')];

test('a search for something to ask for says the manager did not answer', async ({ viewer }) => {
  const view = await searchToAsk(viewer, wanted.type, wanted.title);
  await expect(view.locator('.rq-results')).toContainText(/Radarr/);
  await expect(view.getByRole('button', { name: 'Request', exact: true })).toHaveCount(0);
});

test('an approval says the manager did not take it, and the request waits', async ({ admin, viewer }) => {
  const view = await clickApprove(admin, waiting);
  await expect(admin.locator(TOAST)).toContainText(/Radarr/);
  await expect(view.locator('.row', { hasText: waiting.title }).getByRole('button', { name: 'Approve', exact: true })).toBeEnabled();
  expect(await statusShown(viewer, waiting)).toBe('Waiting for approval');
});

test('the library names the manager as not answering, lists the films once, and plays them', async ({ viewer }) => {
  const rows = await listedWithout(viewer, 'radarr-integration');
  const films = rows.filter((r) => r.media_type === 'movie').map((r) => `${r.title}: ${r.available}`).sort();
  expect(films).toEqual(['bunny', 'elephants', 'general', 'sintel'].map((n) => `${titleOf(n).title}: true`).sort());
  await watch(viewer, 'movie', titleOf('bunny'), { from: 20, to: 40 });
});
