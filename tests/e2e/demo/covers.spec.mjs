// A cover is shown whole in its place, whatever its shape: pictures of every
// shape in the demo's library, wherever a cover is drawn.
import { test, expect } from '@playwright/test';
import { screen } from '@palantarr/e2e';

import { open } from './opening.mjs';

const picture = (w, h) => `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}"><rect width="100%" height="100%" fill="teal"/><circle cx="50%" cy="50%" r="20%" fill="gold"/></svg>`)}`;
/** The shapes, by the title each is given to. */
const SHAPES = { 'Aa square': [600, 600], 'Ab wide': [1600, 900], 'Ac tall': [300, 900], 'Ad cover': [400, 600] };

/** The demo with one book of each shape, and nothing else, in its library. */
async function shaped(page) {
  await page.route(/\/assets\/demo\/library\.json/, async (route) => {
    const response = await route.fetch();
    const library = await response.json();
    const book = library.items.find((i) => i.media_type === 'book');
    const items = Object.entries(SHAPES).map(([title, [w, h]], n) => ({ ...book, id: `s${n}`, external_ids: {}, title, image: picture(w, h) }));
    await route.fulfill({ response, json: { ...library, items, places: [] } });
  });
}

/** Where `img`, and its place's end, are: each picture loaded. */
async function drawn(img) {
  await expect.poll(() => img.evaluate((i) => i.complete && i.naturalWidth > 0)).toBe(true);
  return img.evaluate((i) => {
    const { width, height, top, bottom } = i.getBoundingClientRect();
    const { marginTop, marginBottom } = getComputedStyle(i);
    return { width, height, top: top - parseFloat(marginTop), bottom: bottom + parseFloat(marginBottom) };
  });
}

/** Each of `imgs`, in the shapes' order, is whole in a place `wide` pixels
 *  wide (its own, when left out) and half as high again. */
async function wholeInPlace(imgs) {
  await expect(imgs).toHaveCount(4);
  const all = [];
  for (const [n, [w, h]] of Object.values(SHAPES).entries()) {
    const at = await drawn(imgs.nth(n));
    all.push(at);
    expect(Math.abs(at.width / at.height - w / h) / (w / h), `picture ${n}'s own shape`).toBeLessThan(0.06);
  }
  const place = all[3];
  for (const [n, at] of all.entries()) {
    expect(Math.abs(at.bottom - at.top - place.height), `picture ${n}'s place as high as a cover's`).toBeLessThan(1.5);
    expect(at.width, `picture ${n} within its place`).toBeLessThan(place.width + 1);
  }
  return all;
}

/** The library of those books. */
async function library(page) {
  await shaped(page);
  await page.goto('app.html?demo=1#view?plugin=library&id=library&type=book');
  return screen(page, 'palantarr-library');
}

test('covers of any shape are whole, in line with their titles, and move nothing as they load', async ({ page }) => {
  const lib = await library(page);
  // A shelf's, and the grid's.
  await expect(lib.locator('.covers')).toHaveCount(2);
  for (const covers of await lib.locator('.covers').all()) {
    const imgs = covers.locator('img.cover-art');
    const all = await wholeInPlace(imgs);
    for (const at of all) expect(Math.abs(at.bottom - all[0].bottom), 'each at the bottom of its place').toBeLessThan(1.5);
    const tops = () => covers.locator('.cover-title').evaluateAll((t) => t.map((x) => x.getBoundingClientRect().top));
    const after = await tops();
    for (const top of after) expect(Math.abs(top - after[0]), 'the titles in a line').toBeLessThan(1.5);
    // As before any had loaded: each in its place as the style has it.
    await imgs.evaluateAll((i) => i.forEach((x) => x.removeAttribute('style')));
    for (const [n, top] of (await tops()).entries()) expect(Math.abs(top - after[n]), 'nothing moved').toBeLessThan(1.5);
  }
});

test('and so are the small ones of a list and a table, in the middle of their rows', async ({ page }) => {
  const lib = await library(page);
  const as = lib.locator('select').filter({ hasText: 'Covers' });
  await as.selectOption('list');
  await wholeInPlace(lib.locator('.lib-row img.cover-art'));
  await page.screenshot({ path: test.info().outputPath('list.png') });
  await as.selectOption('table');
  await wholeInPlace(lib.locator('table img.row-thumb'));
  await page.screenshot({ path: test.info().outputPath('table.png') });
});

for (const title of Object.keys(SHAPES)) {
  test(`a title's panel has its cover whole: ${title}`, async ({ page }) => {
    const lib = await library(page);
    await lib.locator('.cover').filter({ hasText: title }).first().click();
    const img = page.locator('#inspector .inspector-poster');
    const at = await drawn(img);
    const [w, h] = SHAPES[title];
    expect(Math.abs(at.width / at.height - w / h) / (w / h)).toBeLessThan(0.06);
    expect(Math.abs(at.bottom - at.top - 126)).toBeLessThan(1.5);
    await page.screenshot({ path: test.info().outputPath('panel.png') });
  });
}

/** The demo's answer `file` with its list `key` one of each shape, made of
 *  the first of it. */
const inShapes = (page, file, key) => page.route(new RegExp(`/assets/demo/${file}\\.json`), async (route) => {
  const response = await route.fetch();
  const answer = await response.json();
  const list = Object.entries(SHAPES).map(([title, [w, h]], n) => ({ ...answer[key][0], id: `s${n}`, external_ids: {}, title, image: picture(w, h) }));
  await route.fulfill({ response, json: { ...answer, [key]: list } });
});

test('so are those of titles found, and of what was asked for', async ({ page }) => {
  await inShapes(page, 'search', 'results');
  await inShapes(page, 'plugins-palantarr-requests-app-all', 'requests');
  await page.goto('app.html?demo=1#view?plugin=search&id=search&q=a');
  await wholeInPlace(page.locator('main img.row-thumb'));
  await page.screenshot({ path: test.info().outputPath('found.png') });
  await page.goto('app.html?demo=1#view?plugin=palantarr-requests&id=requests');
  const asked = await screen(page, 'palantarr-requests');
  await wholeInPlace(asked.locator('img.row-thumb'));
  await page.screenshot({ path: test.info().outputPath('asked.png') });
  await asked.getByRole('button', { name: 'New request' }).click();
  const ask = page.locator('palantarr-request-search');
  await ask.getByRole('searchbox').fill('a');
  await ask.getByRole('searchbox').press('Enter');
  await wholeInPlace(ask.locator('img.rq-cover'));
  await page.screenshot({ path: test.info().outputPath('ask.png') });
});

for (const [title, [w, h]] of Object.entries(SHAPES)) {
  test(`the art of what plays is whole in its square: ${title}`, async ({ page }) => {
    await page.route(/\/assets\/demo\/(library|search)\.json/, async (route) => {
      const response = await route.fetch();
      const answer = await response.json();
      for (const i of answer.items || answer.results) if (i.media_type === 'audiobook') i.image = picture(w, h);
      await route.fulfill({ response, json: answer });
    });
    const overlay = await open(page, 'Frankenstein; or The Modern Prometheus (1818)', 'Play', 'Cori Samuel');
    const at = await drawn(overlay.locator('img.player-audio-art'));
    expect(Math.abs(at.width / at.height - w / h) / (w / h)).toBeLessThan(0.06);
    expect(Math.abs(Math.max(at.width, at.height) - 200), 'as big as its place lets it').toBeLessThan(2.5);
    await page.screenshot({ path: test.info().outputPath('art.png') });
  });
}
