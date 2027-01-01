// From nothing, as a person would: a new stack over shelves they have, its
// plugins approved and set in their pages, beside a book server set up by
// itself; and what whoever isn't an admin may read.
import { openView, screen } from '@palantarr/e2e';

import { runJob } from '../scenario/steps.mjs';
import * as bookserver from './bookserver.mjs';
import { LIBRARY } from './places.mjs';
import { addEntries, approveAll, configure, expect, inUse, library, settled, SETTLES, test, told } from './steps.mjs';
import { AGE_LIMIT, BOOKS } from './titles.mjs';

test.describe.configure({ mode: 'serial', timeout: SETTLES });

test('the admin approves what each plugin asks for', async ({ admin }) => {
  for (const name of ['Palantarr Comics', 'Reader', 'Palantarr Requests', 'Palantarr HTTP directory', 'Komga', 'Age restriction', 'Activity & Discovery']) {
    await approveAll(admin, name);
  }
});

test('the admin sets the book server, the catalogue and the source', async ({ admin }) => {
  await expect.poll(bookserver.ready, { message: 'the book server', timeout: 120_000 }).toBe(true);
  const key = await bookserver.setUp();
  await expect.poll(bookserver.has, { message: 'its books', timeout: 90_000 }).toEqual(Object.values(BOOKS).map((b) => b.title).sort());
  await bookserver.rate();
  await configure(admin, 'Komga', { 'Komga URL': bookserver.KOMGA, 'API key': key, 'Media root': LIBRARY });
  await configure(admin, 'MangaDex', { 'MangaDex API URL': 'http://catalogue', 'MangaDex covers URL': 'http://catalogue', 'Content ratings': ['Safe', 'Suggestive', 'Erotica'] });
  await addEntries(admin, 'Palantarr HTTP directory', 'Directory sources', [
    { Name: 'Open comics', 'Directory URL': 'http://source/comics/', 'Media type': 'comic', 'In the library': 'No' },
  ]);
  await inUse(admin, 'Komga', 'Media root');
  await inUse(admin, 'MangaDex', 'Content ratings');
  await inUse(admin, 'Palantarr HTTP directory', 'Directory sources');
  await runJob(admin, 'Scan comic library');
});

test("the admin says how old a title may be for, for whoever isn't one", async ({ admin, phone }) => {
  // They've signed in: they're in the list.
  await expect.poll(async () => (await library(phone)).rows.length).toBeGreaterThan(0);
  await openView(admin, 'age-restriction', 'limits');
  const limits = await screen(admin, 'palantarr-age-limits');
  const theirs = limits.getByRole('row').filter({ hasText: 'user@example.com' });
  await theirs.getByRole('button', { name: 'Own limit' }).click();
  await theirs.getByLabel('Maximum age').fill(String(AGE_LIMIT));
  await theirs.getByRole('button', { name: 'Save', exact: true }).click();
  await told(admin, 'Saved');
});

test('the shelves are listed, to each what they may read', async ({ admin, phone }) => {
  await settled(admin, phone);
});
