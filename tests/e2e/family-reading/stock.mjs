// Before the stack is up: the shelves filled and the source's files put in
// its folder, the media's folder the person's, whom the images run as; and
// what there's to be from the start.
import { execFileSync } from 'node:child_process';
import { mkdir, mkdtemp, readFile, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { expectedIn } from '../scenario/expected.mjs';
import { folder, save, sha256 } from '../scenario/files.mjs';
import { fixture } from '../scenario/fixtures.mjs';
import { DOWNLOADS, LIBRARY, MEDIA, OFFERED } from './places.mjs';
import { BOOKS, COMICS } from './titles.mjs';

const MAKE = fileURLToPath(new URL('made.py', import.meta.url));
const at = await mkdtemp(path.join(tmpdir(), 'comics-'));
const open = path.join(at, 'open.cbr');
await writeFile(open, await fixture(COMICS.exciting.fixture));

/** `comic`'s file. */
async function made(comic) {
  if (comic.fixture) return fixture(comic.fixture);
  const said = { Series: comic.series, Number: comic.number, Year: comic.year, AgeRating: comic.rating };
  const info = `<?xml version="1.0"?><ComicInfo>${Object.entries(said).map(([k, v]) => `<${k}>${v}</${k}>`).join('')}</ComicInfo>`;
  const file = path.join(at, comic.offered);
  execFileSync('python3', [MAKE, open, file, String(comic.pages), info]);
  return readFile(file);
}

for (const dir of [MEDIA, LIBRARY, `${LIBRARY}/comics`, `${LIBRARY}/books`, DOWNLOADS]) await folder(dir);
await mkdir(OFFERED, { recursive: true });
const digests = {};
for (const comic of Object.values(COMICS)) {
  const bytes = await made(comic);
  digests[comic.filed] = sha256(bytes);
  if (comic.held) await save(`${LIBRARY}/${comic.filed}`, bytes);
  else await writeFile(`${OFFERED}/${comic.offered}`, bytes);
}
for (const book of Object.values(BOOKS)) digests[book.filed] = await save(`${LIBRARY}/${book.filed}`, await fixture(book.fixture));

const held = Object.entries(COMICS).filter(([, c]) => c.held).map(([name]) => name);
await expectedIn('/w/tests/e2e/results/family-reading').nowExpected({ comics: held, digests, places: {} });
