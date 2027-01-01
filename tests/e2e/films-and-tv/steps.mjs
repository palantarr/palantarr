// What the scenario expects, and what there is once it's settled. What the
// admin and someone asking do is the scenarios' own (scenario/people.mjs).
import { expectedIn } from '../scenario/expected.mjs';
import { files, names } from '../scenario/files.mjs';
import { has } from '../scenario/jellyfin.mjs';
import { expect, runEveryJob, said } from '../scenario/people.mjs';
import { downloadsOf } from '../scenario/source.mjs';
import { DOWNLOADS, LIBRARY, RESULTS, SERVED } from './places.mjs';
import { FILMS, SERIES } from './titles.mjs';

export * from '../scenario/people.mjs';

/** The longest it takes, with room: a release left alone five minutes
 *  because its source was away, the job that searches again (every five),
 *  a title told of again by a job each minute, and the minute Jellyfin
 *  waits before it looks. */
export const SETTLES = 900_000;

// --- What there is ---

const MEDIA_FILE = /\.(mp4|mkv|mpg)$/;

/** What there's to be: `titles` (by their names in titles.mjs), the files'
 *  `digests`, and the media server's `key`. */
export const { expected, nowExpected, nowExpecting } = expectedIn(RESULTS);

export const titleOf = (name) => FILMS[name] || SERIES[name];

/** What's fetched from the source, and `endedSince`. */
const { fetched, caught, endedSince } = downloadsOf({ downloads: DOWNLOADS, served: SERVED }, { expected, nowExpected });
export { endedSince };

/** Waits until some of `name`'s files are being fetched, and expects it
 *  from now on. */
export async function caughtUnderWay(name) {
  await caught(name, titleOf(name).filed.map(([file]) => file));
  await nowExpecting(name);
}

/** What there is: the media's files by digest, what's left in the downloads' folder, what
 *  the source gave, what the media server has, what's in the library and
 *  who didn't say, and how each request stands for who asked. */
export async function now(viewer, key) {
  const [filed, left, app] = await Promise.all([files(LIBRARY), names(DOWNLOADS), said(viewer)]);
  return {
    files: Object.fromEntries(Object.entries(filed).filter(([p]) => MEDIA_FILE.test(p))),
    others: Object.keys(filed).filter((p) => !MEDIA_FILE.test(p) && !p.endsWith('.nfo')),
    left,
    fetched: await fetched(),
    server: await has(key, LIBRARY).catch((e) => String(e)),
    ...app,
  };
}

/** The same, as `titles` have it. */
export function asExpected({ titles, digests }) {
  const all = titles.map(titleOf);
  const each = all.flatMap((t) => t.filed.map(([file, at]) => ({ t, file, at })));
  const by = (key, value) => Object.fromEntries(each.map((e) => [key(e), value(e)]));
  return {
    files: by((e) => e.at, (e) => digests[e.file]),
    others: [],
    left: [],
    fetched: by((e) => e.file, () => 1),
    server: each.map((e) => `${e.at}: ${e.t.title}`).sort(),
    failures: [],
    titles: all.map((t) => `${t.title}: available`).sort(),
    requests: Object.fromEntries(all.map((t) => [t.title, 'available'])),
  };
}

/** Waits until there's what's expected, no more and no less, and it's so
 *  still once every plugin's jobs have run again. */
export async function settled(admin, viewer) {
  const all = await expected();
  const want = asExpected(all);
  await expect.poll(() => now(viewer, all.key), { message: 'settled', timeout: SETTLES, intervals: [1000] }).toEqual(want);
  await runEveryJob(admin);
  // A job tries whether it can write to a folder, with a file it takes away
  // at once: only what stays is left behind.
  await expect.poll(() => now(viewer, all.key), { message: 'after every job again', timeout: 10_000 }).toEqual(want);
}
