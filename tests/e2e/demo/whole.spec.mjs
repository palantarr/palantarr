// Nothing to press or fill in is cut off (cut.mjs): every screen of the
// demo, a title of each media type, Your settings and a plugin's, at a
// desktop's, a small window's and a phone's size; the titles' in WebKit too.
// Plugins' screens as the demo has them, in the app, and in frames, as an
// unsigned plugin's are.
import { readFileSync } from 'node:fs';

import { test, expect } from '@playwright/test';

import { screen } from '@palantarr/e2e';

import { SIZES, cutAtSizes, cutOff } from '../cut.mjs';
import { find } from './opening.mjs';

const TITLES = ['Super Tilt Bro', 'Moby-Dick', 'The Time Machine', 'Nosferatu', 'Pepper&Carrot', 'Hokusai Manga', 'Danse macabre'];

const fixture = (name) => JSON.parse(readFileSync(new URL(`../../../web/assets/demo/${name}.json`, import.meta.url), 'utf8'));
const { views } = fixture('contributions');
/** The demo's plugin with the most settings. */
const PLUGIN = fixture('plugins').reduce((most, p) => ((p.settings ?? []).length > (most.settings ?? []).length ? p : most));

/** Plugins' settings drawn, as with a server: the demo has none to keep them,
 *  and leaves their form out. */
async function withSettings(page) {
  await page.route('**/lib/plugin-details.js*', async (route) => {
    const response = await route.fetch();
    await route.fulfill({ response, body: (await response.text()).replace('!isDemo() && !runs_on', '!runs_on') });
  });
  await page.route(`**/demo/plugins-${PLUGIN.id}-settings.json`, (route) => route.fulfill({ json: { settings: PLUGIN.settings } }));
}

/** Each place of the demo: its name, and how it's opened at a desktop's size. */
const PLACES = [
  ...['home', 'plugins', 'users', 'doctor', 'log', ...views.map((v) => `view?${new URLSearchParams({ plugin: v.plugin, id: v.id })}`)]
    .map((hash) => [`#${hash}`, (page) => page.goto(`app.html?demo=1#${hash}`)]),
  ...TITLES.map((title) => [`the title ${title}`, (page) => find(page, title)]),
  ['Your settings', async (page) => {
    await page.goto('app.html?demo=1#home');
    await page.locator('#search-btn').click();
    await page.locator('#palette .palette-item').filter({ hasText: 'Your settings' }).click();
    await expect(page.getByRole('dialog')).toBeVisible();
  }],
  ['Settings', async (page) => {
    await page.goto('app.html?demo=1#home');
    await page.locator('#settings-btn').click();
    await expect(page.getByRole('dialog')).toBeVisible();
  }],
  ["a plugin's settings", async (page) => {
    await withSettings(page);
    await page.goto('app.html?demo=1#plugins');
    await (await screen(page, 'palantarr-store')).getByRole('button', { name: `${PLUGIN.name} settings` }).click();
    await expect(page.locator('#inspector .plugin-settings input').first()).toBeVisible();
  }],
];

/** Plugins' screens in frames, none of them in the app. */
const framed = (page) => page.route('**/demo/contributions.json', async (route) => {
  const response = await route.fetch();
  await route.fulfill({ response, json: { ...(await response.json()), in_app: [] } });
});

test('what is cut off is found, and what only looks it is not', async ({ page }) => {
  const box = (style, inside) => `<div style="width:200px;${style}">${inside}</div>`;
  const tall = '<button style="height:36px">';
  await page.setContent([
    box('height:20px;overflow:hidden', `${tall}half a row</button>`),
    box('height:20px;overflow:auto', `${tall}a tiny scrollbar</button>`),
    box('overflow:hidden', '<input style="width:260px" aria-label="too wide">'),
    // Scrolled to, shortened on purpose, or put away.
    box('height:60px;overflow:auto', `<div style="height:300px"></div>${tall}further down</button>`),
    box('overflow:hidden;text-overflow:ellipsis;white-space:nowrap', '<a href="#x">a title much longer than its place is wide, shortened</a>'),
    '<div style="position:fixed;left:-300px;width:280px">' + tall + 'a closed drawer</button></div>',
  ].join(''));
  expect(await cutOff(page)).toEqual([
    'button "half a row" is cut 16px in height by div',
    'button "a tiny scrollbar" is cut in height by div',
    'input "too wide" is cut 60px across by div',
  ]);
});

test('a row that only says something says all of it, and one that opens may shorten it', async ({ page }) => {
  await page.goto('app.html?demo=1#doctor');
  await expect(page.locator('main .row').first()).toBeVisible();
  await page.locator('main').evaluate((main) => {
    const row = (kind, title = '<span class="row-title">A long name of something, and more of it</span>') => `<div class="row ${kind}"><span class="tag">Allowed</span>${title}<span class="row-sub">${'Hand releases to whoever fetches them, and hear how each went. '.repeat(3)}</span><span class="row-meta"><button class="btn btn-xs">Approve</button></span></div>`;
    main.innerHTML = `<div class="rows">${['static', 'static tight', 'static two-line', 'static tight kept-row'].map((kind) => row(kind)).join('')}${row('static', '<button class="row-title row-open">It opens</button>')}</div>`;
  });
  expect(await cutAtSizes(page)).toEqual([]);
  await page.setViewportSize(SIZES[2]);
  await page.addStyleTag({ content: '.row-sub { white-space: nowrap !important; }' });
  await expect.poll(() => cutOff(page)).toEqual(['span "Hand releases to whoever fetches them, a" hides words, in a row that doesn\'t open']);
});

test('what is still on its way out is not cut off', async ({ page }) => {
  // Longer on its way than two looks are apart, as in a browser slow to draw.
  await page.setContent(`<style>nav { position: fixed; left: 0; width: 250px; transition: left 3s steps(1, jump-both) }
    @media (max-width: 500px) { nav { left: -300px } }</style><nav><button style="width:100%">a menu sliding away</button></nav>`);
  expect(await cutAtSizes(page, [SIZES[2], SIZES[0]])).toEqual([]);
});

test("Home's tiles grow to be whole, and are as laid out again once wide", async ({ page }) => {
  const places = () => page.locator('.home-grid .grid-stack-item').evaluateAll((items) => items.map(({ gridstackNode: { x, y, w, h } }) => [x, y, w, h].join()));
  await page.setViewportSize(SIZES[0]);
  await page.goto('app.html?demo=1#home');
  await expect(page.locator('.home-stats-grid > *').first()).toBeVisible();
  await expect.poll(() => cutOff(page)).toEqual([]);
  const wide = await places();
  await page.setViewportSize(SIZES[2]);
  await expect.poll(places).not.toEqual(wide);
  await expect.poll(() => cutOff(page)).toEqual([]);
  await page.setViewportSize(SIZES[0]);
  await expect.poll(places).toEqual(wide);
});

test("the library's own frame is whole, in a window 364px high too, and is found cut when it stands at that itself", async ({ page }) => {
  await framed(page);
  await page.setViewportSize({ width: 1024, height: 364 });
  await page.goto('app.html?demo=1#view?plugin=library&id=library');
  const frame = page.locator('main iframe.plugin-frame');
  await expect(frame.contentFrame().locator('button.cover').first()).toBeVisible();
  await expect.poll(() => cutOff(page)).toEqual([]);
  await page.setViewportSize({ width: 1024, height: 768 });
  await expect.poll(() => cutOff(page)).toEqual([]);
  // Again while its covers come, each telling it its height.
  await expect.poll(async () => {
    await frame.evaluate((f) => { f.style.height = '364px'; });
    return (await cutOff(page)).join();
  }).toMatch(/in height by its frame/);
});

test('what plugins say at length cuts nothing off', async ({ page }) => {
  const long = 'Nothing its source lists fits the quality profile it is asked in';
  await page.route(/plugins-palantarr-requests-app-(mine|all)\.json/, async (route) => {
    const response = await route.fetch();
    const { requests, ...rest } = await response.json();
    await route.fulfill({ response, json: { ...rest, requests: requests.map((r) => ({ ...r, message: long })) } });
  });
  // What a report is of, picked from a list of them.
  await page.route('**/plugins-reports-app-reports.json', async (route) => {
    const response = await route.fetch();
    const datasets = [{ plugin: 'demo-books', id: 'wordy', label: long, fields: [] }];
    await route.fulfill({ response, json: { ...(await response.json()), datasets } });
  });
  for (const [plugin, id] of [['palantarr-requests', 'requests'], ['palantarr-requests', 'mine'], ['reports', 'reports']]) {
    await page.goto('about:blank');
    await page.goto(`app.html?demo=1#view?plugin=${plugin}&id=${id}`);
    await expect(page.locator('main .report-card, main .rows .row').first()).toBeVisible();
    expect.soft(await cutAtSizes(page), id).toEqual([]);
  }
});

for (const how of ['in the app', 'in frames']) {
  test.describe(`plugins' screens ${how}`, () => {
    for (const [name, open] of PLACES) {
      test(`nothing to press is cut off: ${name}`, async ({ page }) => {
        page.setDefaultTimeout(15_000);
        if (how === 'in frames') await framed(page);
        await page.setViewportSize(SIZES[0]);
        await open(page);
        expect(await cutAtSizes(page)).toEqual([]);
      });
    }
  });
}
