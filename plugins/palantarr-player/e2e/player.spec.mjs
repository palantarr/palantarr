// Player: palantarr-player's viewer for video and audio, in the viewer overlay. Opened by Play on an item that has a video or audio file.
import { readFileSync } from 'node:fs';
import { test, expect, needsPlugin, openViewer } from '@palantarr/e2e';

/** The first item of `type` in the library with a file `kind` (a pattern on
 *  its content type) plays, or the test is skipped. */
async function firstPlayable(page, type, kind) {
  const res = await page.request.get(`/api/v1/library/page?media_types=${type}&limit=25`);
  expect(res.status()).toBe(200);
  const { rows = [] } = await res.json();
  const item = rows.find((r) => (r.asset_types || []).some((t) => kind.test(t)));
  test.skip(!item, `no ${type} with a ${kind} file in this stack's library`);
  return item;
}

/** `seconds` of silence, as a WAV: 8-bit at 8 kHz. */
function silence(seconds) {
  const samples = Buffer.alloc(8000 * seconds, 128);
  const head = Buffer.alloc(44);
  head.write('RIFF', 0);
  head.writeUInt32LE(36 + samples.length, 4);
  head.write('WAVEfmt ', 8);
  [16, 0x10001, 8000, 8000, 0x80001].forEach((word, n) => head.writeUInt32LE(word, 16 + n * 4));
  head.write('data', 36);
  head.writeUInt32LE(samples.length, 40);
  return Buffer.concat([head, samples]);
}

/** An episode of two 30-second tracks nothing on the stack has, its place
 *  kept as `kept`; `saved` gathers the places the player sends. */
async function twoTracks(page, kept = []) {
  const episode = {
    plugin: 'probe-audio', media_type: 'podcast', id: 'ep-bundle', title: 'Orbital Podcast', subtitle: 'Season 1',
    asset_types: ['audio/mpeg'], in_library: false, fields: {},
  };
  await page.route('**/api/v1/downloads/probe-audio/podcast/ep-bundle/assets', (route) => route.fulfill({
    json: {
      assets: [
        { id: 't1', filename: '01-intro.mp3', role: 'primary', content_type: 'audio/mpeg' },
        { id: 't2', filename: '02-orbit.mp3', role: 'primary', content_type: 'audio/mpeg' },
      ],
    },
  }));
  await page.route('**/api/v1/downloads/probe-audio/podcast/ep-bundle/grant/*', (route) => {
    const id = route.request().url().split('/').pop();
    route.fulfill({ json: { url: `/api/v1/asset-grants/probe-${id}`, expires_in: 300 } });
  });
  const saved = [];
  await page.route('**/api/v1/progress/probe-audio/podcast/ep-bundle', (route) => {
    if (route.request().method() === 'PUT') saved.push(route.request().postDataJSON());
    return route.fulfill({ json: { items: kept, updated: [], failures: [] } });
  });
  // In ranges, as the server sends a file: a browser can't seek without.
  const track = silence(30);
  await page.route('**/api/v1/asset-grants/probe-t*', (route) => {
    const from = Number(/^bytes=(\d+)-/.exec(route.request().headers().range || '')?.[1] || 0);
    return route.fulfill({
      status: 206, contentType: 'audio/wav', body: track.subarray(from),
      headers: {
        'access-control-allow-origin': '*', 'accept-ranges': 'bytes',
        'content-range': `bytes ${from}-${track.length - 1}/${track.length}`,
      },
    });
  });
  return { episode, saved };
}

test.describe('Player', () => {
  test.beforeEach(async ({ page }) => { await needsPlugin(page, 'palantarr-player'); });

  test('Play streams a library video over a grant URL; the overlay docks, floats, moves, resizes and remembers where it floated', async ({ page }) => {
    const playable = await firstPlayable(page, 'movie', /^video\//);
    const grants = [];
    page.on('response', (res) => { if (res.url().includes('/api/v1/asset-grants/')) grants.push(res.status()); });
    const { overlay, frame } = await openViewer(page, playable, 'Play');
    const video = frame.locator('video');
    await expect(video).toBeVisible({ timeout: 10000 });
    await expect.poll(async () => await video.getAttribute('src'), { timeout: 10000 }).toMatch(/\/api\/v1\/asset-grants\//);
    await expect.poll(() => grants.length, { timeout: 10000 }).toBeGreaterThan(0);
    expect([200, 206]).toContain(grants[0]);
    // Dock to bottom bar, verify it collapses without unmounting, then expand back.
    await overlay.getByRole('button', { name: 'Dock viewer to bottom bar' }).click();
    await expect(overlay).toHaveClass(/\bdocked\b/);
    await expect(overlay.getByRole('button', { name: 'Expand viewer' })).toBeVisible();
    await overlay.getByRole('button', { name: 'Expand viewer' }).click();
    await expect(overlay).not.toHaveClass(/\bdocked\b/);
    await expect(video).toBeVisible();

    // Float it in a miniplayer: inside the window, the video still showing,
    // moved by its head and resized from its corner.
    const view = page.viewportSize();
    await overlay.getByRole('button', { name: 'Float viewer in a miniplayer' }).click();
    await expect(overlay).toHaveClass(/\bmini\b/);
    await expect(overlay).toHaveAttribute('aria-modal', 'false');
    await expect(video).toBeVisible();
    const box = async () => overlay.boundingBox();
    const floated = await box();
    expect(floated.width).toBeLessThan(view.width / 2);
    expect(floated.x + floated.width).toBeLessThanOrEqual(view.width);
    expect(floated.y + floated.height).toBeLessThanOrEqual(view.height);

    const title = overlay.locator('.viewer-overlay-title');
    const grip = await title.boundingBox();
    await page.mouse.move(grip.x + 20, grip.y + grip.height / 2);
    await page.mouse.down();
    await page.mouse.move(grip.x - 280, grip.y - 180, { steps: 8 });
    await page.mouse.up();
    const moved = await box();
    expect(moved.x).toBeLessThan(floated.x - 200);
    expect(moved.y).toBeLessThan(floated.y - 100);

    const handle = overlay.getByRole('button', { name: 'Resize miniplayer' });
    const corner = await handle.boundingBox();
    await page.mouse.move(corner.x + corner.width / 2, corner.y + corner.height / 2);
    await page.mouse.down();
    await page.mouse.move(corner.x + 120, corner.y + 80, { steps: 8 });
    await page.mouse.up();
    const resized = await box();
    expect(resized.width).toBeGreaterThan(moved.width + 80);
    expect(resized.height).toBeGreaterThan(moved.height + 40);

    // Closed and played again, it floats where it was left.
    await overlay.getByRole('button', { name: 'Close viewer' }).click();
    await expect(overlay).toBeHidden();
    await page.locator('#inspector').getByRole('button', { name: 'Play', exact: true }).click();
    await overlay.getByRole('button', { name: 'Float viewer in a miniplayer' }).click();
    await expect.poll(async () => {
      const b = await box();
      return [Math.round(b.x), Math.round(b.y), Math.round(b.width), Math.round(b.height)];
    }).toEqual([Math.round(resized.x), Math.round(resized.y), Math.round(resized.width), Math.round(resized.height)]);

    // The app is used beside it, the video playing on.
    await page.locator('.sidebar').getByRole('link', { name: 'Home', exact: true }).click();
    await expect(page).toHaveURL(/#home/);
    await expect(overlay).toHaveClass(/\bmini\b/);
    await expect(video).toBeVisible();

    await overlay.getByRole('button', { name: 'Close viewer' }).click();
    await expect(overlay).toBeHidden();
  });

  test("A film the browser can't play is played as its server converts it, and says which it is", async ({ page }) => {
    const film = {
      plugin: 'probe-video', media_type: 'movie', id: 'f1', title: 'Orbit Line', asset_types: ['video/x-matroska'], in_library: false, fields: {},
    };
    const cors = { 'access-control-allow-origin': '*' };
    const assets = [
      { id: 'file', filename: 'orbit.mkv', role: 'primary', content_type: 'video/x-matroska' },
      { id: 'live', filename: 'orbit', role: 'primary', content_type: 'application/vnd.apple.mpegurl', converts: 'file' },
    ];
    await page.route('**/api/v1/downloads/probe-video/movie/f1/assets', (route) => route.fulfill({ json: { assets } }));
    await page.route('**/api/v1/downloads/probe-video/movie/f1/grant/*', (route) => route.fulfill({
      json: { url: `/api/v1/asset-grants/probe-${route.request().url().split('/').pop()}`, expires_in: 300 },
    }));
    await page.route('**/api/v1/progress/probe-video/movie/f1', (route) => route.fulfill({ json: { items: [] } }));
    await page.route('**/api/v1/asset-grants/probe-file', (route) => route.fulfill({ headers: cors, contentType: 'video/x-matroska', body: 'no film' }));
    const asked = [];
    await page.route('**/api/v1/asset-grants/probe-live/*', (route) => {
      const name = route.request().url().split('/').pop();
      asked.push(name);
      const contentType = name.endsWith('.m3u8') ? 'application/vnd.apple.mpegurl' : 'video/mp4';
      return route.fulfill({ headers: cors, contentType, body: readFileSync(new URL(`../tests/converted/${name}`, import.meta.url)) });
    });

    const { overlay, frame } = await openViewer(page, film, 'Play');
    const video = frame.locator('video');
    await expect(frame.getByRole('combobox', { name: 'How it plays' })).toHaveValue('converted', { timeout: 15000 });
    await expect.poll(() => video.evaluate((v) => [v.videoWidth, Math.round(v.duration)]), { timeout: 15000 }).toEqual([160, 8]);
    await video.evaluate((v) => { v.muted = true; return v.play(); });
    await expect.poll(() => video.evaluate((v) => v.currentTime), { timeout: 15000 }).toBeGreaterThan(2);
    expect(asked[0]).toBe('index.m3u8');
    expect(asked).toContain('1.m4s');
    // In a window of its own, where this browser has them.
    if (await video.evaluate((v) => v.ownerDocument.pictureInPictureEnabled)) {
      const poppedOut = () => video.evaluate((v) => v.ownerDocument.pictureInPictureElement === v);
      await frame.getByRole('button', { name: 'Pop out' }).click();
      await expect.poll(poppedOut).toBe(true);
      await frame.getByRole('button', { name: 'Pop out' }).click();
      await expect.poll(poppedOut).toBe(false);
    }
    await overlay.getByRole('button', { name: 'Close viewer' }).click();
    await expect(overlay).toBeHidden();
  });

  test('An episode of two tracks: artwork or its fallback, title, skip back 15s and on 30s, speed kept across tracks, and it docks', async ({ page }) => {
    const { episode } = await twoTracks(page);
    const { overlay, frame } = await openViewer(page, episode, 'Play');
    await expect(frame.locator('.player-audio-stage')).toBeVisible({ timeout: 10000 });
    await expect(frame.locator('.player-audio-stage')).toContainText('Orbital Podcast');
    await expect(frame.getByRole('button', { name: 'Skip back 15 seconds' })).toBeVisible();
    await expect(frame.getByRole('button', { name: 'Skip forward 30 seconds' })).toBeVisible();
    const speed = frame.getByRole('combobox', { name: 'Playback speed' });
    await expect(speed).toBeVisible();
    await speed.selectOption('1.5');
    await expect(speed).toHaveValue('1.5');
    const tracks = frame.getByRole('combobox', { name: 'Select track' });
    await expect(tracks).toBeVisible();
    await frame.getByRole('button', { name: 'Next →' }).click();
    await expect(tracks).toHaveValue('1');
    // What the lock screen and the media keys go by.
    await expect.poll(() => tracks.evaluate(() => navigator.mediaSession.metadata?.artist)).toContain('02-orbit');
    expect(await tracks.evaluate(() => navigator.mediaSession.metadata.title)).toBe('Orbital Podcast');
    await expect(speed).toHaveValue('1.5');

    await overlay.getByRole('button', { name: 'Dock viewer to bottom bar' }).click();
    await expect(overlay).toHaveClass(/\bdocked\b/);
    await overlay.getByRole('button', { name: 'Close viewer' }).click();
    await expect(overlay).toBeHidden();
  });

  test('It starts at the track and second last kept, and keeps where it is paused', async ({ page }) => {
    const { episode, saved } = await twoTracks(page, [{ cursor: '1:12:2', position: 0.7, finished: false }]);
    const { overlay, frame } = await openViewer(page, episode, 'Play');
    await expect(frame.getByRole('combobox', { name: 'Select track' })).toHaveValue('1');
    const audio = frame.locator('audio');
    await expect.poll(() => audio.evaluate((a) => a.currentTime)).toBeGreaterThanOrEqual(12);
    await audio.evaluate(async (a) => { a.muted = true; await a.play(); a.currentTime = 20; a.pause(); });
    await expect.poll(() => saved.at(-1)?.cursor).toBe('1:20:2');
    expect(saved.at(-1).finished).toBe(false);
    await overlay.getByRole('button', { name: 'Close viewer' }).click();
    await expect(overlay).toBeHidden();
  });
});
