// What the scenario expects, and what there is once it's settled. What the
// admin and someone asking do is the scenarios' own (scenario/people.mjs).
import { stat } from 'node:fs/promises';
import path from 'node:path';

import { expectedIn } from '../scenario/expected.mjs';
import { files, names } from '../scenario/files.mjs';
import { has } from '../scenario/jellyfin.mjs';
import { expect, runEveryJob, said } from '../scenario/people.mjs';
import { changes, grabbed, holds, managerOf, RADARR, SONARR, titlesIn } from './managers.mjs';
import { DOWNLOADS, LIBRARY, RESULTS } from './places.mjs';
import { ASKED, HELD, titleOf } from './titles.mjs';

export * from '../scenario/people.mjs';
export { titleOf };

/** The longest it takes, with room: a download, the managers' look at the
 *  download client each minute, and the minute Jellyfin waits before it
 *  looks. */
export const SETTLES = 600_000;

/** What there's to be: `titles` (by their names in titles.mjs), the files'
 *  `digests`, the media server's `key`, and `before`: how much each manager
 *  had been asked to change before palantarr was there. */
export const { expected, nowExpected, nowExpecting } = expectedIn(RESULTS);

/** Waits until some of `name`'s files are being fetched, and expects it
 *  from now on. */
export async function caughtUnderWay(name) {
  const [{ file, at }] = titleOf(name).files;
  await expect.poll(() => names(DOWNLOADS), { message: `${name}, being fetched`, timeout: 90_000 }).toEqual([expect.stringContaining(file)]);
  expect(await names(LIBRARY), 'filed already').not.toContain(at);
  await nowExpecting(name);
}

/** A manager writes each title's details beside its files, when it likes. */
const isDetails = (name) => name.endsWith('.nfo');

/** What each file in the library is but its bytes: the same file, last
 *  written when it was. */
async function written() {
  const each = await Promise.all((await names(LIBRARY)).filter((n) => !isDetails(n)).map(async (name) => {
    const { ino, mtimeMs } = await stat(path.join(LIBRARY, name));
    return [name, `${ino} ${mtimeMs}`];
  }));
  return Object.fromEntries(each);
}

/** What the managers were asked to change since palantarr was there. */
export async function asked({ before }) {
  const since = async (manager) => (await changes(manager)).slice(before[manager.name]).map((c) => c.said);
  return { Radarr: await since(RADARR), Sonarr: await since(SONARR) };
}

/** How much each was asked so far. */
export const askedSoFar = async () => ({ Radarr: (await changes(RADARR)).length, Sonarr: (await changes(SONARR)).length });

/** What there is: the library's files by digest (but the managers' details), what's left of the
 *  downloads, what each manager has, fetched and was asked, what the media
 *  server has, and what the app says. */
export async function now(viewer, all) {
  const [filed, left, app, managers] = await Promise.all([
    files(LIBRARY), names(DOWNLOADS), said(viewer),
    Promise.all([RADARR, SONARR].map(async (m) => ({ holds: await holds(m), titles: await titlesIn(m), grabbed: await grabbed(m) }))),
  ]);
  return {
    files: Object.fromEntries(Object.entries(filed).filter(([name]) => !isDetails(name))),
    left,
    managers,
    asked: await asked(all),
    server: await has(all.key, LIBRARY).catch((e) => String(e)),
    ...app,
  };
}

/** The same, as `titles` have it. */
export function asExpected({ titles, digests }) {
  const all = titles.map(titleOf);
  const each = all.flatMap((t) => t.files.map(({ file, at }) => ({ t, file, at })));
  const fetched = titles.filter((name) => ASKED[name]).map(titleOf);
  const of = (manager, some) => some.filter((t) => managerOf(t) === manager);
  const added = (manager) => of(manager, fetched).map(() => `POST /api/v3/${manager.titles}: 201`);
  return {
    files: Object.fromEntries(each.map((e) => [e.at, digests[e.at]])),
    left: [],
    managers: [RADARR, SONARR].map((manager) => ({
      holds: each.filter((e) => managerOf(e.t) === manager).map((e) => `${e.at}: ${e.t.id}`).sort(),
      titles: of(manager, all).map((t) => t.id).sort(),
      grabbed: of(manager, fetched).flatMap((t) => t.files.map((f) => f.file.replace(/\.mp4$/, ''))).sort(),
    })),
    asked: { Radarr: added(RADARR), Sonarr: added(SONARR) },
    server: each.map((e) => `${e.at}: ${e.t.title}`).sort(),
    failures: [],
    titles: all.map((t) => `${t.title}: available`).sort(),
    requests: Object.fromEntries(fetched.map((t) => [t.title, 'available'])),
  };
}

/** Waits until there's what's expected, no more and no less; and it's so
 *  still once every plugin's jobs have run again, each file as it was
 *  written before. */
export async function settled(admin, viewer) {
  const all = await expected();
  const want = asExpected(all);
  await expect.poll(() => now(viewer, all), { message: 'settled', timeout: SETTLES, intervals: [1000] }).toEqual(want);
  const files = await written();
  expect(files, 'none written again').toMatchObject(all.written || {});
  await runEveryJob(admin);
  // A job tries whether it can write to a folder, with a file it takes away
  // at once: only what stays is left behind.
  await expect.poll(() => now(viewer, all), { message: 'after every job again', timeout: 10_000 }).toEqual(want);
  expect(await written(), 'none written by a job').toEqual(files);
  await nowExpected({ ...all, written: files });
}

/** The names of what's there before palantarr is. */
export const HELD_NAMES = Object.keys(HELD);
