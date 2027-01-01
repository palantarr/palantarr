// A scenario's downloads from its source: what's under way, and what the
// source gave whole, by its log.
import { readFile } from 'node:fs/promises';

import { expect } from '@playwright/test';

import { names } from './files.mjs';

/** Those into the folder `downloads`, by the source's log `served`; what's
 *  under way is kept in what's `expected` (expected.mjs). */
export function downloadsOf({ downloads, served }, { expected, nowExpected }) {
  /** Each file the source gave whole, and when. */
  const wholes = async () => (await readFile(served, 'utf8')).split('\n').filter(Boolean).map((l) => JSON.parse(l))
    .filter((l) => l.method === 'GET' && !l.file.endsWith('/') && l.status === 200 && l.whole === 'OK')
    .map((l) => ({ file: l.file.split('/').pop(), at: l.at }));

  /** How often each file was fetched whole. */
  const fetched = async () => {
    const times = {};
    for (const { file } of await wholes()) times[file] = (times[file] || 0) + 1;
    return times;
  };

  /** Waits until something is being fetched, which is to be `offered`, the
   *  source's names of `name`'s files, none of them whole yet. */
  const caught = async (name, offered) => {
    await expect.poll(async () => (await names(downloads)).length, { message: `${name}, being fetched`, timeout: 60_000 }).toBeGreaterThan(0);
    const already = Object.keys(await fetched());
    expect(offered.filter((file) => already.includes(file)), 'whole already').toEqual([]);
    await nowExpected({ ...await expected(), underWay: offered });
  };

  /** What was under way when it was `since` (a time in seconds) was: each
   *  file's fetch ended after it. */
  const endedSince = async (since) => {
    const { underWay = [], ...all } = await expected();
    const ended = (await wholes()).filter((l) => underWay.includes(l.file));
    for (const { file, at } of ended) expect(Date.parse(at) / 1000, `${file}, fetched after`).toBeGreaterThanOrEqual(Number(since));
    await nowExpected(all);
  };

  return { fetched, caught, endedSince };
}
