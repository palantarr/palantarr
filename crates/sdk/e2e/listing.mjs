// A plugin's listing pictures (its `screenshots` in a plugin store's index):
// the plugin run for real, against answers its upstream gave when its tests
// were recorded, or made up in their shape. A plugin keeps them in
// `e2e/listing.capture.mjs`:
//
//   import { listing, recorded } from '@palantarr/e2e/listing';
//
//   listing('shelf-integration', {
//     settings: (upstream) => ({ url: upstream, apiKey: 'recorded' }),
//     answers: recorded(new URL('../tests/upstream/answers', import.meta.url)),
//   }, async ({ library }) => {
//     await library('book', ['Emma'], 'shelf-integration-library');
//   });
//
// Taken on a stack with no login, whose plugins reach this process at
// E2E_UPSTREAM_HOST, once the Doctor minds nothing there, and written to
// E2E_SHOTS. Nothing here goes to the internet, but the files a plugin fetches
// once approved. Titles and art are made up, in the public domain or openly
// licensed: `works` are the demo's.
import { readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import path from 'node:path';

import { test, expect } from '@playwright/test';

import { answerTo } from './answers.mjs';
import { healthy } from './doctor.mjs';
import { approve } from './grants.mjs';
import { openView, screen, settled } from './palantarr.mjs';
import { still } from './still.mjs';

export { recorded } from './answers.mjs';

/** What stands in a recorded answer for its upstream's address (crates/corpus). */
const RECORDED_AT = 'http://upstream.invalid';
/** How long a plugin takes to go by its settings, and the server to ask it
 *  again if it failed before it had them. */
const TAKES = 240_000;

/** Works of `type` that may be shown, each with its cover as an answer:
 *  `{ n, title, by, year, genres, cover }`. They're the demo's, in E2E_DEMO
 *  (web/assets/demo), whose licences each cover has beside it in its plugin. */
export function works(type) {
  const demo = process.env.E2E_DEMO || 'demo';
  const { items } = JSON.parse(readFileSync(path.join(demo, 'library.json'), 'utf8'));
  return items.filter((i) => i.media_type === type && i.image).map(({ title, image, fields }, n) => ({
    n: n + 1,
    title,
    by: (fields.director || fields.artist || fields.author || [''])[0],
    year: fields.year,
    genres: fields.genre || [],
    platform: fields.platform,
    cover: { file: path.join(demo, 'images', image.replace(/^.*\/plugins\/([^/]+)\/images\//, '$1/')) },
  }));
}

/** Made-up films, series and comics, for what would otherwise list others' works. */
export const MADE_UP = {
  films: [{ title: 'Harbour Lights', year: 2026 }, { title: 'The Long Field', year: 2025 }, { title: 'Northern Glass', year: 2026 }],
  series: [{ title: 'The Weather Station', year: 2025 }, { title: 'Lowland', year: 2026 }, { title: 'Second Platform', year: 2024 }],
  comics: [['Lantern Weekly', 2026], ['Lowland Tales', 2025], ['Signal & Fog', 2026], ['The Tide Tables', 2024]]
    .map(([title, year], i) => ({ id: `00000000-0000-4000-8000-00000000000${i + 1}`, title, year })),
};

/** Films for a catalogue's lists: the demo's and the made-up ones, and those
 *  of them that are `trending`. */
export function films() {
  const real = works('movie');
  return { all: [...real, ...MADE_UP.films], trending: [...real, MADE_UP.films[0]] };
}

/** Art for a made-up title, as an answer: its words on a plain cover, or on
 *  a sheet of `paper`. */
export const drawn = (title, by = '', { paper = false } = {}) => ({ html: paper ? sheet(title, by) : jacket(title, by) });

const COVER = 'margin:0;height:100vh;box-sizing:border-box;padding:28px;font-family:Georgia,serif;display:flex;flex-direction:column;justify-content:space-between';
/** The same colour each time for the same title. */
const hue = (title) => [...title].reduce((h, c) => (h * 31 + c.codePointAt(0)) % 360, 7);
const words = (title, by) => `<h1 style="margin:0;font-size:46px;line-height:1.1">${escaped(title)}</h1><p style="margin:0;font-size:22px">${escaped(by)}</p>`;
const escaped = (text) => text.replaceAll('&', '&amp;').replaceAll('<', '&lt;');
const jacket = (title, by) => `<body style="${COVER};color:#fff;background:linear-gradient(160deg,hsl(${hue(title)} 45% 42%),hsl(${(hue(title) + 50) % 360} 55% 18%))">${words(title, by)}`;
const sheet = (title, by) => `<body style="${COVER};color:#222;background:#fbfaf5">${words(title, by)}${'<hr style="width:100%;border:0;border-top:6px solid #d5d2c8;margin:0">'.repeat(9)}`;

/** The picture a `drawn` answer is, by `browser`. */
async function draw(browser, html) {
  const page = await browser.newPage({ viewport: { width: 400, height: 600 } });
  try {
    await page.setContent(html);
    return await page.screenshot();
  } finally {
    await page.close();
  }
}

/** Serves `answers`: its address, what it was asked that it has no answer
 *  to, and what stops it. */
async function upstream(answers, browser) {
  const unanswered = new Set();
  let url;
  const server = createServer(async (req, res) => {
    const chunks = [];
    for await (const chunk of req) chunks.push(chunk);
    const found = answerTo(answers, { method: req.method, target: req.url, body: Buffer.concat(chunks).toString() });
    if (found === undefined) {
      unanswered.add(`${req.method} ${req.url} ${Buffer.concat(chunks).toString().slice(0, 300)}`);
      res.writeHead(404).end();
      return;
    }
    if (found.file) {
      res.writeHead(200, { 'content-type': found.file.endsWith('.png') ? 'image/png' : 'image/jpeg' }).end(readFileSync(found.file));
      return;
    }
    if (found?.html) {
      res.writeHead(200, { 'content-type': 'image/png' }).end(await draw(browser, found.html));
      return;
    }
    const { status = 200, body, cookies = [], headers } = found?.body === undefined ? { body: found } : found;
    const text = typeof body === 'string' ? body : JSON.stringify(body);
    const type = text.startsWith('<') ? 'application/xml' : 'application/json';
    res.writeHead(status, { 'content-type': type, ...headers, ...(cookies.length && { 'set-cookie': cookies }) });
    res.end(text.replaceAll(RECORDED_AT, url));
  });
  const host = process.env.E2E_UPSTREAM_HOST;
  await new Promise((listening) => { server.listen(host ? 80 : 0, host ? '0.0.0.0' : '127.0.0.1', listening); });
  url = host ? `http://${host}` : `http://127.0.0.1:${server.address().port}`;
  return { url, unanswered, stop: () => { server.closeAllConnections(); server.close(); } };
}

/** Puts `values` in `plugin`'s settings. */
async function set(page, plugin, values) {
  const res = await page.request.put(`/api/v1/plugins/${plugin}/settings`, { data: { values } });
  expect(res.ok(), `${plugin}'s settings: ${await res.text()}`).toBe(true);
}

/** The images of a frame that are on the screen (a frame may be taller than
 *  it) and aren't there to see. */
const unseen = async () => {
  const missing = Array.from(document.images).filter((img) => !(img.complete && img.naturalWidth));
  if (!missing.length) return [];
  const seen = await new Promise((told) => {
    const watching = new IntersectionObserver((entries) => { watching.disconnect(); told(entries.filter((e) => e.isIntersecting)); });
    missing.forEach((img) => watching.observe(img));
  });
  return seen.filter((e) => e.intersectionRect.width).map((e) => e.target.src);
};

/** The steps a capture takes its pictures by, on `page`. */
function steps(page, plugin) {
  /** Shoots `target` (the page, or a part of it) once nothing in it loads,
   *  in a plugin's frame too, and every image in view has. */
  async function shoot(name, target = page) {
    for (const frame of page.frames()) {
      await settled(frame);
      await expect.poll(() => frame.evaluate(unseen), { message: `${name}: images in view that didn't load`, timeout: 15_000 }).toEqual([]);
    }
    // What slides in has.
    await page.waitForTimeout(500);
    await healthy(page);
    await expect(page.locator('#doctor-label')).toHaveText('Healthy');
    const file = path.join(process.env.E2E_SHOTS || 'results', `${name}.png`);
    await (target === page ? still(page, file) : target.screenshot({ path: file }));
  }
  /** Home in the app started anew, which knows the plugins there are now,
   *  once the Doctor has nothing left to mind. */
  async function home() {
    await healthy(page, { within: TAKES });
    await page.goto('/app.html#home');
    await page.reload();
  }
  /** Opens a screen by `open` until it has `shown`: its plugin takes its
   *  settings the next time it's heard from, and a list may be kept a while. */
  const until = (open, element, shown, press) => expect(async () => {
    await home();
    await open();
    const view = await screen(page, element);
    if (press) await view.getByRole('button', { name: press, exact: true }).click();
    for (const text of shown) await expect(view).toContainText(text, { timeout: 5000 });
    await expect(view.locator('.empty-state')).toHaveCount(0);
  }).toPass({ timeout: TAKES });
  /** The library of `type`, once it has the titles `shown`: `name`'s picture, if it has one. */
  async function library(type, shown, name) {
    await until(() => openView(page, 'library', 'library', { type }), 'palantarr-library', shown);
    if (name) await shoot(name);
    return screen(page, 'palantarr-library');
  }
  /** The panel of the title called `title`, over the library of `type`, once it says `shown`. */
  async function title(type, called, shown, name) {
    const list = await library(type, [called]);
    await list.locator('button.cover:not(.shelf *), button.lib-row').filter({ hasText: called }).first().click();
    const panel = page.locator('#inspector');
    for (const text of [called, ...shown]) await expect(panel).toContainText(text);
    await shoot(name);
  }
  /** Asks `of` for a title, as a person does. */
  async function request(of, type, id, called) {
    const res = await page.request.post('/api/v1/plugins/palantarr-requests/app/requests', { data: { plugin: of, media_type: type, item_id: id, title: called } });
    expect(res.ok(), `${called} asked of ${of}: ${await res.text()}`).toBe(true);
  }
  /** What a search for `words` finds, once it says `shown`. */
  async function search(words, shown, name) {
    await until(() => openView(page, 'search', 'search', { q: words }), 'palantarr-search', shown);
    await shoot(name);
  }
  /** `of`'s view `id`, whose screen is `element`, once it says `shown`, with
   *  its button `press` pressed first if one is given. */
  async function view([of, id, element], shown, name, press) {
    await until(() => openView(page, of, id), element, shown, press);
    await shoot(name);
  }
  /** The plugin's settings, `called` as the store has it. */
  async function settings(called, name) {
    await home();
    await page.goto('/app.html#plugins');
    await (await screen(page, 'palantarr-store')).getByRole('button', { name: `${called} settings`, exact: true }).click();
    const heading = page.locator('#inspector').getByText('Settings', { exact: true }).first();
    await expect(heading).toBeVisible();
    await heading.scrollIntoViewIfNeeded();
    await shoot(name);
  }
  /** The plugin's Home widget headed `label`, once it says `shown`. */
  async function widget(label, shown, name) {
    const card = page.locator('.home-grid .home-widget-card').filter({ has: page.getByText(label, { exact: true }) });
    await expect(async () => {
      await home();
      await expect(card).toBeVisible({ timeout: 10_000 });
      for (const text of shown) await expect(card).toContainText(text, { timeout: 5000 });
      await expect(card.locator('.home-widget-err')).toHaveCount(0);
    }).toPass({ timeout: TAKES });
    await card.scrollIntoViewIfNeeded();
    await shoot(name, card);
  }
  return { page, plugin, home, shoot, library, title, request, search, view, settings, widget };
}

/** Takes `plugin`'s listing pictures by `take` (given the steps above), its
 *  settings `settings(url)`, beside a provider of each capability it
 *  `needs` (E2E_PROVIDERS says who, and how each is set up), its upstream at `url` answering `answers`
 *  (requests to answers: a body, `{ status, headers, body }`, a
 *  work's `cover`, `drawn` art, or what gives one). */
export function listing(plugin, { settings = () => ({}), needs = [], answers = {} }, take) {
  test(plugin, async ({ page, browser }) => {
    test.setTimeout(600_000);
    const providers = needs.length ? (await import(process.env.E2E_PROVIDERS)).default : {};
    const beside = needs.map((capability) => providers[capability]);
    const served = await upstream(Object.assign({}, ...beside.map((p) => p.answers), answers), browser);
    try {
      await approve(page);
      for (const p of beside) if (p.settings) await set(page, p.plugin, p.settings(served.url));
      await set(page, plugin, settings(served.url));
      await take(steps(page, plugin));
    } finally {
      if (served.unanswered.size) console.log(`${plugin}'s upstream has no answer to:\n  ${[...served.unanswered].join('\n  ')}`);
      served.stop();
    }
  });
}
