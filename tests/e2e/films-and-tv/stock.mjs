// Before the stack is up: the source's files put in its folders, and the
// media's folder made the person's, whom the images run as.
import { mkdir, writeFile } from 'node:fs/promises';

import { folder } from '../scenario/files.mjs';
import { published } from '../scenario/fixtures.mjs';
import { MEDIA, OFFERED } from './places.mjs';
import { FILMS, SERIES } from './titles.mjs';

for (const [dir, titles] of [['films', FILMS], ['series', SERIES]]) {
  await mkdir(`${OFFERED}/${dir}`, { recursive: true });
  for (const { file, fixture } of Object.values(titles).flatMap((t) => t.offered)) {
    await writeFile(`${OFFERED}/${dir}/${file}`, await published(fixture));
  }
}
await folder(MEDIA);
