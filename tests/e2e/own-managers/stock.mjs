// Before anything is up: the library on disk, what the indexer's torrents
// are of, and the download client's own settings.
import { pbkdf2Sync, randomBytes } from 'node:crypto';
import { mkdir, writeFile } from 'node:fs/promises';
import path from 'node:path';

import { folder, save } from '../scenario/files.mjs';
import { published } from '../scenario/fixtures.mjs';
import { QBITTORRENT } from './managers.mjs';
import { DOWNLOADS, LIBRARIES, LIBRARY, MEDIA, OFFERED, PROGRAMS } from './places.mjs';
import { ASKED, HELD } from './titles.mjs';

/** `bytes` (an MP4's) as `file`'s own: a box at the end that players pass
 *  over, naming it. */
function marked(bytes, file) {
  const box = Buffer.from(`\0\0\0\0free${file}`);
  box.writeUInt32BE(box.length);
  return Buffer.concat([bytes, box]);
}

const filesOf = (titles) => Object.values(titles).flatMap((t) => t.files);

for (const dir of [MEDIA, LIBRARY, DOWNLOADS, ...LIBRARIES.map((l) => l.dir)]) await folder(dir);
for (const { file, from, at } of filesOf(HELD)) {
  // Each folder on the way to it the person's too.
  const dirs = path.dirname(at).split('/');
  for (let n = 1; n <= dirs.length; n += 1) await folder(path.join(LIBRARY, ...dirs.slice(0, n)));
  await save(path.join(LIBRARY, at), marked(await published(from), file));
}
await mkdir(OFFERED, { recursive: true });
for (const { file, from } of filesOf(ASKED)) await writeFile(`${OFFERED}/${file}`, marked(await published(from), file));

// Set as its own pages would: the account, where downloads go, a finished
// one stopped at once, and no one looked for beyond a torrent's own source.
const salt = randomBytes(16);
const key = pbkdf2Sync(QBITTORRENT.password, salt, 100_000, 64, 'sha512');
await mkdir(`${PROGRAMS}/qbittorrent/qBittorrent`, { recursive: true });
await writeFile(`${PROGRAMS}/qbittorrent/qBittorrent/qBittorrent.conf`, `[BitTorrent]
Session\\DefaultSavePath=${DOWNLOADS}
Session\\DHTEnabled=false
Session\\GlobalMaxRatio=0
Session\\LSDEnabled=false
Session\\PeXEnabled=false
Session\\ShareLimitAction=Stop

[LegalNotice]
Accepted=true

[Network]
PortForwardingEnabled=false

[Preferences]
WebUI\\Username=${QBITTORRENT.username}
WebUI\\Password_PBKDF2="@ByteArray(${salt.toString('base64')}:${key.toString('base64')})"
`);
