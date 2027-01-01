// A scenario's files, as whoever runs it has them: what's in a folder, by
// SHA-256, and a program of theirs writing there.
import { createHash } from 'node:crypto';
import { createReadStream } from 'node:fs';
import { chown, mkdir, readdir, rename, writeFile } from 'node:fs/promises';
import path from 'node:path';

/** Whom the images run as: the person whose files these are. */
const PERSON = 65532;
/** What was replaced, kept in each folder. */
const RECYCLED = '.palantarr-recycled';

export const sha256 = (bytes) => createHash('sha256').update(bytes).digest('hex');

/** The digest of the file at `at`, however large. */
export async function digestOf(at) {
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(at)) hash.update(chunk);
  return hash.digest('hex');
}

/** Makes `dir` a folder of the person's. */
export async function folder(dir) {
  await mkdir(dir, { recursive: true });
  await chown(dir, PERSON, PERSON);
}

/** Saves `bytes` as `file` as a program does: whole beside it, then in its
 *  place. The digest. */
export async function save(file, bytes) {
  await folder(path.dirname(file));
  const beside = `${file}.tmp`;
  await writeFile(beside, bytes);
  await chown(beside, PERSON, PERSON);
  await rename(beside, file);
  return sha256(bytes);
}

/** Every file under `dir`, by its path in it. The folder's own mark and
 *  what was replaced in it are left out. */
export async function names(dir) {
  const found = (await readdir(dir, { recursive: true, withFileTypes: true })).filter((entry) => entry.isFile());
  return found
    .map((entry) => path.relative(dir, path.join(entry.parentPath, entry.name)))
    .filter((name) => !name.startsWith('.palantarr-by-') && !name.startsWith(`${RECYCLED}/`));
}

/** Every file under `dir`, by its path in it: its digest. One taken away
 *  since it was listed isn't there. */
export async function files(dir) {
  const found = {};
  for (const name of await names(dir)) {
    const digest = await digestOf(path.join(dir, name)).catch((e) => { if (e.code !== 'ENOENT') throw e; });
    if (digest) found[name] = digest;
  }
  return found;
}
