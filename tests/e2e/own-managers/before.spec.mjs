// The programs the person already has, before palantarr: each manager with
// its titles, and the media server with the same.
import { test } from '@playwright/test';
import { expect } from '@palantarr/e2e';

import { digestOf } from '../scenario/files.mjs';
import { has, look, ready, setUp as setUpServer } from '../scenario/jellyfin.mjs';
import { answers, holds, RADARR, setUp, SONARR, takeOn } from './managers.mjs';
import { LIBRARIES, LIBRARY, OFFERED } from './places.mjs';
import { asExpected, askedSoFar, HELD_NAMES, nowExpected, titleOf } from './steps.mjs';
import { ASKED, HELD } from './titles.mjs';

test.describe.configure({ mode: 'serial' });

const digests = {};

test('each file is what it was made', async () => {
  for (const { at } of Object.values(HELD).flatMap((t) => t.files)) digests[at] = await digestOf(`${LIBRARY}/${at}`);
  for (const { file, at } of Object.values(ASKED).flatMap((t) => t.files)) digests[at] = await digestOf(`${OFFERED}/${file}`);
  expect(new Set(Object.values(digests)).size, 'no two alike').toBe(Object.keys(digests).length);
});

test('the managers have the films and the series there are', async () => {
  const want = asExpected({ titles: HELD_NAMES, digests });
  for (const [n, manager] of [RADARR, SONARR].entries()) {
    await expect.poll(() => answers(manager), { message: manager.name, timeout: 120_000 }).toBe(true);
    await setUp(manager);
    for (const title of HELD_NAMES.map(titleOf).filter((t) => (t.type === 'Movies') === (manager === RADARR))) await takeOn(title);
    await expect.poll(() => holds(manager), { message: `${manager.name}'s files`, timeout: 120_000 }).toEqual(want.managers[n].holds);
  }
});

test('the media server has the same', async () => {
  await expect.poll(ready, { message: 'the media server', timeout: 90_000 }).toBe(true);
  const key = await setUpServer(LIBRARIES, { watches: true });
  await look(key);
  await expect.poll(() => has(key, LIBRARY), { message: "the media server's titles", timeout: 120_000 }).toEqual(asExpected({ titles: HELD_NAMES, digests }).server);
  await nowExpected({ titles: HELD_NAMES, digests, key, before: await askedSoFar() });
});
