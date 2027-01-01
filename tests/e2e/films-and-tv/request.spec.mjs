// Someone who isn't an admin asks for a film and a series; an admin
// approves; each is found, fetched and filed, and they watch it.
import { screen } from '@palantarr/e2e';

import { titlePanel } from '../scenario/pictures.mjs';
import { askedFor, expect, nowExpecting, settled, statusShown, test, titleOf, watch } from './steps.mjs';

test.describe.configure({ mode: 'serial' });

const [film, series] = [titleOf('sintel'), titleOf('ranger')];

test('a film asked for and approved is fetched at its best, filed, and on the media server', async ({ admin, viewer }) => {
  await askedFor(viewer, admin, 'Movies', film);
  await nowExpecting('sintel');
  await settled(admin, viewer);
});

test("a series asked for and approved has its episode, the same", async ({ admin, viewer }) => {
  await askedFor(viewer, admin, 'Series', series);
  await nowExpecting('ranger');
  await settled(admin, viewer);
});

test("a title the media server has too is still its manager's to act on", async ({ admin }) => {
  for (const [type, { title }] of [['movie', film], ['series', series]]) {
    await titlePanel(admin, type, title);
    const releases = await screen(admin, `palantarr-${type}-releases`);
    await expect(releases.getByRole('button', { name: 'Releases', exact: true })).toBeVisible();
    await admin.screenshot({ path: test.info().outputPath(`${type}.png`) });
  }
});

test('whoever asked is told both are available, and plays them', async ({ viewer }) => {
  for (const title of [film, series]) expect(await statusShown(viewer, title)).toBe('Available');
  await watch(viewer, 'movie', film, { from: 0, to: 20 });
  await watch(viewer, 'series', series, { from: 0, to: 600 });
});

test('each goes on from where it was left', async ({ viewer }) => {
  await watch(viewer, 'movie', film, { from: 20, to: 30 });
  await watch(viewer, 'series', series, { from: 600, to: 700 });
});
