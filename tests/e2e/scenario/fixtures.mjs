// The repository's own open media, whose pins are the live tests'
// (tests/e2e-integration/src/fixtures.rs), fetched once, held to their
// digests and kept where theirs are.
import { mkdir, readFile, rename, writeFile } from 'node:fs/promises';
import path from 'node:path';

import { unstalled } from '../../../.github/scripts/lib/unstalled.mjs';
import { sha256 } from './files.mjs';

const PINS = '/w/tests/e2e-integration/src/fixtures.rs';
const KEPT = '/w/target/fixtures';
/** How much of a file is pinned, of one whose head alone is. */
const HEAD_BYTES = 1024 * 1024;

const PIN = '"([^"]+)",\\s*(?:sha256: )?"([0-9a-f]{64})"';

/** The bytes of the live tests' fixture `name`. */
export async function fixture(name) {
  const pin = (await readFile(PINS, 'utf8')).match(new RegExp(`const ${name}: Fixture[^=]*= Fixture \\{\\s*url: ${PIN}`));
  if (!pin) throw new Error(`no fixture ${name} in ${PINS}`);
  return kept(pin[1], pin[2]);
}

/** The bytes of the live tests' fixture published as `file`; its head,
 *  where that's what's pinned. */
export async function published(file) {
  const pins = (await readFile(PINS, 'utf8')).matchAll(new RegExp(`(url: |head\\(\\s*)${PIN}`, 'g'));
  const pin = [...pins].find(([, , url]) => decodeURIComponent(url.split('/').pop()) === file);
  if (!pin) throw new Error(`no fixture published as ${file} in ${PINS}`);
  return kept(pin[2], pin[3], { head: pin[1].startsWith('head') });
}

/** The bytes at `url`, asked for again after each of `waits` (ms) while its
 *  server fails, is busy, drops the connection or says nothing for `quiet`
 *  ms. */
export async function fetched(url, init = {}, waits = [2000, 10_000, 30_000], quiet = undefined) {
  for (const wait of [...waits, null]) {
    let failed;
    try {
      const res = await unstalled(url, init, { quiet });
      if (res.ok) return res.bytes;
      failed = new Error(`${url}: HTTP ${res.status}`);
      if (res.status < 500 && res.status !== 429) throw Object.assign(failed, { final: true });
    } catch (e) {
      if (e.final) throw e;
      failed = failed ?? new Error(`${url}: ${e.cause?.message ?? e.message}`);
    }
    if (wait === null) throw failed;
    console.warn(`${failed.message}; asking again in ${wait / 1000}s`);
    await new Promise((later) => setTimeout(later, wait));
  }
}

/** What's at `url`, or its head alone, held to `digest`. */
async function kept(url, digest, { head = false } = {}) {
  const at = path.join(KEPT, digest);
  const had = await readFile(at).catch(() => null);
  if (had && sha256(had) === digest) return had;
  const bytes = await fetched(url, head ? { headers: { range: `bytes=0-${HEAD_BYTES - 1}` } } : {});
  if (sha256(bytes) !== digest) throw new Error(`${url} is ${sha256(bytes)}, not ${digest}`);
  await mkdir(KEPT, { recursive: true });
  await writeFile(`${at}.partial`, bytes);
  await rename(`${at}.partial`, at);
  return bytes;
}
