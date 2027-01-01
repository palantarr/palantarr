// The listing's picture: two made-up channels told of what's asked for, one
// of which was away once and is tried again.
// Beside: demo-books
import { expect } from '@playwright/test';
import { listing } from '@palantarr/e2e/listing';

const APP = '/api/v1/plugins/notifications/app';
let told = 0;

listing('notifications', {
  needs: ['requested'],
  settings: (upstream) => ({ channels: [
    { name: 'Family chat', kind: 'webhook', url: `${upstream}/family`, enabled: true },
    { name: 'Phone', kind: 'ntfy', url: upstream, target: 'phone', enabled: true },
  ] }),
  answers: {
    'POST /family': () => { told += 1; return { status: told === 2 ? 503 : 200, body: {} }; },
    'POST /phone': {},
  },
}, async ({ page, request, view }) => {
  const heard = (what) => expect.poll(async () => what(await (await page.request.get(`${APP}/logs`)).json()), { timeout: 120_000 }).toBe(true);
  await heard(({ channels }) => channels.length === 2);
  await request('demo-books', 'book', 'b5', "Alice's Adventures in Wonderland");
  await heard(({ logs }) => logs.length >= 2);
  await request('demo-books', 'book', 'b6', 'Moby-Dick; or, The Whale');
  await heard(({ logs }) => logs.some((l) => !l.ok));
  const tried = await page.request.post(`${APP}/test`, { data: { channel: 'Family chat' } });
  expect((await tried.json()).results).toMatchObject([{ channel: 'Family chat', ok: true }]);
  await view(['notifications', 'notifications', 'palantarr-notifications'], ['Phone', 'HTTP 503', 'notifications.test'], 'notifications-view');
});
