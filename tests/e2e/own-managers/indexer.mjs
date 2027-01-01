// A stand-in for an indexer (Torznab): the files the source offers, each a
// torrent fetched from the source alone.
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { createServer } from 'node:http';

import { OFFERED } from './places.mjs';
import { ASKED } from './titles.mjs';

const HERE = 'http://indexer';
const SOURCE = 'http://source/';
const CATEGORY = { Movies: 2000, Series: 5000 };
/** How many bytes each of a torrent's hashes is of. */
const PIECE = 256 * 1024;

/** `value` as a torrent writes it, an object's keys in order. */
function bencoded(value) {
  if (Buffer.isBuffer(value)) return Buffer.concat([Buffer.from(`${value.length}:`), value]);
  if (typeof value === 'string') return bencoded(Buffer.from(value));
  if (typeof value === 'number') return Buffer.from(`i${value}e`);
  const parts = Object.keys(value).sort().flatMap((k) => [bencoded(k), bencoded(value[k])]);
  return Buffer.concat([Buffer.from('d'), ...parts, Buffer.from('e')]);
}

function torrentOf(file) {
  const bytes = readFileSync(`${OFFERED}/${file}`);
  const pieces = [];
  for (let at = 0; at < bytes.length; at += PIECE) pieces.push(createHash('sha1').update(bytes.subarray(at, at + PIECE)).digest());
  const info = { length: bytes.length, name: file, 'piece length': PIECE, pieces: Buffer.concat(pieces) };
  return { size: bytes.length, torrent: bencoded({ info, 'url-list': SOURCE }) };
}

const releases = Object.values(ASKED).flatMap(({ type, files }) => files.map(({ file }) => ({
  file, name: file.replace(/\.mp4$/, ''), category: CATEGORY[type], ...torrentOf(file),
})));

const words = (s) => s.toLowerCase().split(/[^a-z0-9]+/).filter(Boolean);

/** What's found by `query`: every word asked for in its name; all, asked
 *  for none (what's new). */
function found(query) {
  const kinds = (query.get('cat') || '').split(',').filter(Boolean).map((c) => Math.floor(Number(c) / 1000) * 1000);
  const [season, episode] = ['season', 'ep'].map((k) => query.get(k)?.padStart(2, '0'));
  const part = season ? `.S${season}E${episode || ''}` : '';
  return releases.filter(({ name, category }) => (!kinds.length || kinds.includes(category))
    && name.includes(part) && words(query.get('q') || '').every((w) => words(name).includes(w)));
}

const CAPS = `<?xml version="1.0" encoding="UTF-8"?>
<caps><server title="Open media"/><limits max="100" default="100"/><searching>
<search available="yes" supportedParams="q"/><movie-search available="yes" supportedParams="q"/>
<tv-search available="yes" supportedParams="q,season,ep"/></searching>
<categories><category id="2000" name="Movies"/><category id="5000" name="TV"/></categories></caps>`;

const item = ({ file, name, size, category }) => `<item><title>${name}</title><guid>${HERE}/${name}</guid>
<pubDate>Tue, 01 Dec 2026 12:00:00 +0000</pubDate><size>${size}</size>
<enclosure url="${HERE}/${file}.torrent" length="${size}" type="application/x-bittorrent"/>
<torznab:attr name="category" value="${category}"/><torznab:attr name="seeders" value="5"/><torznab:attr name="peers" value="5"/></item>`;

const feed = (all) => `<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:torznab="http://torznab.com/schemas/2015/feed"><channel><title>Open media</title>
${all.map(item).join('\n')}</channel></rss>`;

createServer((req, res) => {
  const { pathname, searchParams } = new URL(req.url, HERE);
  console.log(`${req.method} ${req.url}`);
  if (pathname === '/api') {
    res.writeHead(200, { 'content-type': 'application/xml' });
    res.end(searchParams.get('t') === 'caps' ? CAPS : feed(found(searchParams)));
    return;
  }
  const release = releases.find((r) => pathname === `/${r.file}.torrent`);
  res.writeHead(release ? 200 : 404, { 'content-type': 'application/x-bittorrent' });
  res.end(release?.torrent);
}).listen(80);
