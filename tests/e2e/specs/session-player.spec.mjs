// The app's player for a session (web/lib/session-player.js) in a sandboxed
// frame like its own, a stand-in for its host and for the plugin at the
// other end of its stream: the place it keeps, the menu it draws, and text
// and the clipboard. No plugin needed on the stack.
import { readFileSync } from 'node:fs';

import { test, expect, running } from '@palantarr/e2e';

const LIB = ['el.js', 'session-player.js'];
const FRAME = `<!DOCTYPE html><body><script type="module">
  import { HOST_HELPERS } from '/player/el.js';
  import '/player/session-player.js';
  const told = window.told = [];
  const player = document.createElement('palantarr-session-player');
  player.palantarr = {
    ...HOST_HELPERS,
    toast: (message) => told.push(['toast', message]),
    itemProgress: async () => {
      if (window.name === 'unread') throw new Error('the store is down');
      return { items: [{ item_id: 't1', position: 0.5, cursor: 'side b', finished: false }] };
    },
    saveItemProgress: async (place) => { told.push(['kept', place]); },
    startSession: async (size, place) => {
      told.push(['started', place]);
      return { state: 'started', id: 's1', url: 'ws://session.test/stream', alive_every_secs: 20, inputs: { keys: true, pointer: true, pads: 0 } };
    },
    keepSession: async () => ({ state: 'running' }),
    endSession: async () => { told.push(['ended']); },
  };
  document.body.append(player);
</script>`;

/** A white picture, two pixels square, after a frame's header. */
const PICTURE = Buffer.concat([
  Buffer.from([1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]),
  Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAIAAAD91JpzAAAADklEQVR42mP4DwYMEAoAU7oL9YXEbhEAAAAASUVORK5CYII=', 'base64'),
]);

/** The player open in its frame, named `name`: it, what it told its host,
 *  what the plugin `heard`, and `say(message)` as the plugin. */
async function open(page, name = '') {
  const heard = [];
  let stream = null;
  await page.routeWebSocket('ws://session.test/stream', (ws) => {
    stream = ws;
    ws.onMessage((m) => {
      const message = JSON.parse(m);
      heard.push(message);
      if (message.type !== 'hello') return;
      ws.send(JSON.stringify({ type: 'picture', codec: 'png', size: { width: 2, height: 2 } }));
      ws.send(PICTURE);
    });
  });
  for (const file of LIB) {
    const body = readFileSync(new URL(`../../../web/lib/${file}`, import.meta.url), 'utf8');
    await page.route(`**/player/${file}`, (route) => route.fulfill({ contentType: 'text/javascript', headers: { 'access-control-allow-origin': '*' }, body }));
  }
  await page.route('**/player/frame', (route) => route.fulfill({ contentType: 'text/html', body: FRAME }));
  await page.route('**/player/', (route) => route.fulfill({
    contentType: 'text/html',
    body: `<!DOCTYPE html><textarea></textarea><iframe name="${name}" src="/player/frame" sandbox="allow-scripts" allow="fullscreen; autoplay; gamepad" style="width:900px;height:600px"></iframe>`,
  }));
  await page.goto('/player/');
  const frame = page.frameLocator('iframe');
  await expect(frame.getByRole('status')).toHaveText('Connected · 2×2');
  const inside = page.frames().find((f) => f.url().endsWith('/player/frame'));
  return {
    frame,
    heard,
    say: (message) => stream.send(JSON.stringify(message)),
    told: () => inside.evaluate(() => window.told),
    close: () => inside.evaluate(() => document.querySelector('palantarr-session-player').end()),
  };
}

/** The messages of `type` the plugin heard. */
const of = (heard, type) => heard.filter((m) => m.type === type);

test('It says it runs from its first picture until it ends or tells what it does', async ({ page }) => {
  const { frame, say } = await open(page);
  await running(frame);
  say({ type: 'progress', step: 'Reading it again' });
  await expect(frame.locator('[data-running]')).toHaveCount(0);
  say({ type: 'ended', message: 'It took nothing', failed: true });
  await expect(frame.getByText('The session failed: It took nothing')).toBeVisible();
  await expect(frame.locator('[data-running]')).toHaveCount(0);
});

test('It starts where the user got to, and keeps the last place said as it closes', async ({ page }) => {
  const s = await open(page);
  expect(await s.told()).toEqual([['started', { position: 0.5, cursor: 'side b', finished: false }]]);
  s.say({ type: 'place', place: { position: 0.6, cursor: 'side b 2', finished: false } });
  s.say({ type: 'place', place: { position: 0.7, cursor: 'side b 3', finished: false, newer: 1 } });
  s.say({ type: 'smell', of: 'rain' });
  // Said in order: once the menu is there, the places were heard.
  s.say({ type: 'choices', groups: [{ label: 'Side', actions: [{ id: 'a', label: 'Turn over' }] }] });
  await expect(s.frame.getByRole('button', { name: 'Options' })).toBeVisible();
  await s.close();
  expect((await s.told()).slice(1).sort()).toEqual([['ended'], ['kept', { position: 0.7, cursor: 'side b 3', finished: false }]]);
});

test("A place that couldn't be read is said, with Retry, and nothing is kept over it", async ({ page }) => {
  const s = await open(page, 'unread');
  expect(await s.told()).toEqual([['started', null]]);
  s.say({ type: 'place', place: { position: 0.1, finished: true } });
  await expect(s.frame.getByText(/Couldn't read your saved place \(the store is down\)/)).toBeVisible();
  await s.frame.getByRole('button', { name: 'Retry' }).click();
  await expect.poll(async () => (await s.told()).map(([what]) => what)).toEqual(['started', 'ended', 'started']);
});

test('Choices are a menu by the keys: the current one marked, one chosen sent, and marked once the plugin says so', async ({ page }) => {
  const s = await open(page);
  const button = s.frame.getByRole('button', { name: 'Options' });
  await expect(button).toBeHidden();
  const groups = (current) => [
    { label: 'Voice', options: [{ id: 'v1', label: 'First' }, { id: 'v2', label: 'Second' }], current },
    { label: 'Tape', actions: [{ id: 'turn', label: 'Turn over' }] },
  ];
  s.say({ type: 'choices', groups: groups('v1') });
  await button.click();
  const first = s.frame.getByRole('group', { name: 'Voice' }).getByRole('menuitemradio', { name: 'First' });
  await expect(first).toBeChecked();
  await expect(first).toBeFocused();
  await page.keyboard.press('ArrowDown');
  // Sent again while it's open: the focus stays where it was.
  s.say({ type: 'choices', groups: groups('v1') });
  await expect(s.frame.getByRole('menuitemradio', { name: 'Second' })).toBeFocused();
  await page.keyboard.press('Enter');
  await expect.poll(() => of(s.heard, 'choose')).toEqual([{ type: 'choose', id: 'v2' }]);
  await expect(s.frame.getByRole('menu')).toBeHidden();
  s.say({ type: 'choices', groups: groups('v2') });
  await button.click();
  await expect(s.frame.getByRole('menuitemradio', { name: 'Second' })).toBeChecked();
  await page.keyboard.press('Escape');
  await expect(s.frame.getByRole('menu')).toBeHidden();
  expect(of(s.heard, 'key'), "the menu's keys aren't the session's").toEqual([]);
  s.say({ type: 'choices', groups: [] });
  await expect(button).toBeHidden();
});

test('Text goes only while the session takes it: typed by an input method, and pasted by the user', async ({ page }) => {
  const s = await open(page);
  const text = 'über\n日本';
  await page.locator('body > textarea').fill(text);
  const paste = async () => {
    await page.locator('body > textarea').selectText();
    await page.keyboard.press('ControlOrMeta+C');
    await s.frame.locator('canvas').click();
    await page.keyboard.press('ControlOrMeta+V');
  };
  await paste();
  await page.keyboard.press('x');
  await expect.poll(() => of(s.heard, 'key').filter((k) => k.down).map((k) => k.code).slice(-2), 'keys like any other').toEqual(['KeyV', 'KeyX']);
  await expect(s.frame.getByRole('button', { name: /Send text|Copy text/ })).toHaveCount(0);
  s.say({ type: 'takes', text: true, paste: true });
  await expect(s.frame.getByRole('button', { name: 'Send text' })).toBeVisible();
  expect(of(s.heard, 'paste')).toEqual([]);
  await paste();
  await expect.poll(() => of(s.heard, 'paste')).toEqual([{ type: 'paste', text }]);
  // As an input method puts it in: no key says it.
  await page.keyboard.insertText('日');
  await expect.poll(() => of(s.heard, 'text')).toEqual([{ type: 'text', text: '日' }]);

  await s.frame.getByRole('button', { name: 'Send text' }).click();
  await s.frame.getByRole('textbox', { name: 'Text to send' }).fill('by hand');
  await s.frame.getByRole('button', { name: 'Send', exact: true }).click();
  await expect.poll(() => of(s.heard, 'paste').length).toBe(2);
  s.say({ type: 'takes' });
  await expect(s.frame.getByRole('button', { name: 'Send text' })).toBeHidden();
});

test("The session's text is copied when the user asks, and never otherwise", async ({ page }) => {
  const s = await open(page);
  const outside = page.locator('body > textarea');
  const clipboard = async () => {
    await outside.fill('');
    await outside.press('ControlOrMeta+V');
    return outside.inputValue();
  };
  await outside.fill('mine');
  await outside.selectText();
  await page.keyboard.press('ControlOrMeta+C');
  s.say({ type: 'takes', copy: true });
  s.say({ type: 'copied', text: 'theirs, unasked' });
  await expect(s.frame.getByRole('button', { name: 'Copy text' })).toBeVisible();
  expect(await clipboard()).toBe('mine');
  await s.frame.getByRole('button', { name: 'Copy text' }).click();
  await expect.poll(() => of(s.heard, 'copy').length).toBe(1);
  s.say({ type: 'copied', text: 'theirs' });
  await expect.poll(async () => (await s.told()).at(-1)).toEqual(['toast', 'Copied']);
  expect(await clipboard()).toBe('theirs');
});
