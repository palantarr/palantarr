// A shelf with one book on it, a recording under sounds/ and a film under films/, as an open directory listing: what
// palantarr-http-directory puts in the library, since the demo plugins'
// titles have no files to keep. The book is made here, in the public domain:
// the opening of a story from 1892, twice over so that it has pages to turn.
import { readFileSync } from 'node:fs';
import http from 'node:http';
import { crc32 } from 'node:zlib';

const TITLE = 'The Yellow Wallpaper';
const AUTHOR = 'Charlotte Perkins Gilman';
const OPENING = [
  'It is very seldom that mere ordinary people like John and myself secure ancestral halls for the summer.',
  'A colonial mansion, a hereditary estate, I would say a haunted house, and reach the height of romantic felicity—but that would be asking too much of fate!',
  'Still I will proudly declare that there is something queer about it.',
  'Else, why should it be let so cheaply? And why have stood so long untenanted?',
  'John laughs at me, of course, but one expects that in marriage.',
  'John is practical in the extreme. He has no patience with faith, an intense horror of superstition, and he scoffs openly at any talk of things not to be felt and seen and put down in figures.',
];

const XML = '<?xml version="1.0" encoding="UTF-8"?>';
const chapter = (n) => `${XML}<html xmlns="http://www.w3.org/1999/xhtml"><head><title>${TITLE}</title></head><body><h1>${TITLE}</h1><h2>Part ${n}</h2>${
  [...OPENING, ...OPENING].map((p) => `<p>${p}</p>`).join('')}</body></html>`;

/** Enough that two turns aren't its end in a wide window, where each is one
 *  spread: a book finished opens at its start. */
const CHAPTERS = [1, 2, 3, 4, 5];
const EPUB = zip([
  // First, as the format asks.
  ['mimetype', 'application/epub+zip'],
  ['META-INF/container.xml', `${XML}<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>`],
  ['content.opf', `${XML}<package version="3.0" unique-identifier="id" xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">urn:palantarr:shelf</dc:identifier><dc:title>${TITLE}</dc:title><dc:creator>${AUTHOR}</dc:creator><dc:language>en</dc:language></metadata><manifest>${
    CHAPTERS.map((n) => `<item id="c${n}" href="c${n}.xhtml" media-type="application/xhtml+xml"/>`).join('')}</manifest><spine>${
    CHAPTERS.map((n) => `<itemref idref="c${n}"/>`).join('')}</spine></package>`],
  ...CHAPTERS.map((n) => [`c${n}.xhtml`, chapter(n)]),
]);

/** A ZIP of `files` (`[name, text]`), stored as they are. */
function zip(files) {
  const entries = [];
  const index = [];
  let at = 0;
  for (const [name, text] of files) {
    const [path, body] = [Buffer.from(name), Buffer.from(text)];
    // Version, flags, method, time, date (1 January 1980), checksum, sizes, name's length, no extra.
    const about = Buffer.alloc(26);
    about.writeUInt16LE(20, 0);
    about.writeUInt16LE(0x21, 8);
    about.writeUInt32LE(crc32(body), 10);
    about.writeUInt32LE(body.length, 14);
    about.writeUInt32LE(body.length, 18);
    about.writeUInt16LE(path.length, 22);
    entries.push(Buffer.from('PK\x03\x04'), about, path, body);
    const where = Buffer.alloc(14);
    where.writeUInt32LE(at, 10);
    index.push(Buffer.from('PK\x01\x02\x14\x00'), about, where, path);
    at += 4 + about.length + path.length + body.length;
  }
  const listed = Buffer.concat(index);
  const end = Buffer.alloc(18);
  end.writeUInt16LE(files.length, 4);
  end.writeUInt16LE(files.length, 6);
  end.writeUInt32LE(listed.length, 8);
  end.writeUInt32LE(at, 12);
  return Buffer.concat([...entries, listed, Buffer.from('PK\x05\x06'), end]);
}

/** A recording to listen to: a minute of a quiet tone, 8-bit at 8 kHz. */
const WAV = (() => {
  const samples = Buffer.from(Array.from({ length: 8000 * 60 }, (_, n) => 128 + Math.round(8 * Math.sin(n / 6))));
  const head = Buffer.alloc(44);
  head.write('RIFF', 0);
  head.writeUInt32LE(36 + samples.length, 4);
  head.write('WAVEfmt ', 8);
  head.writeUInt32LE(16, 16);
  head.writeUInt16LE(1, 20);
  head.writeUInt16LE(1, 22);
  head.writeUInt32LE(8000, 24);
  head.writeUInt32LE(8000, 28);
  head.writeUInt16LE(1, 32);
  head.writeUInt16LE(8, 34);
  head.write('data', 36);
  head.writeUInt32LE(samples.length, 40);
  return Buffer.concat([head, samples]);
})();

/** The player's own sample film (its tests/converted), in one piece: 8 s. */
const FILM = Buffer.concat(['init.mp4', '0.m4s', '1.m4s', '2.m4s', '3.m4s'].map((part) => readFileSync(`/film/${part}`)));
const OTHERS = [
  { folder: '/sounds/', name: 'Night Signal.wav', type: 'audio/wav', body: WAV },
  { folder: '/films/', name: 'Orbit Line.mp4', type: 'video/mp4', body: FILM },
];

const FILE = `${TITLE}.epub`;
http.createServer((req, res) => {
  const other = OTHERS.find(({ folder }) => req.url.startsWith(folder));
  if (other && req.url === other.folder) {
    res.writeHead(200, { 'content-type': 'text/html' })
      .end(`<h1>Index of ${other.folder}</h1><pre><a href="${encodeURIComponent(other.name)}">${other.name}</a>  27-Dec-2026 12:00  ${other.body.length}</pre>`);
  } else if (other) {
    res.writeHead(200, { 'content-type': other.type, 'content-length': other.body.length }).end(other.body);
  } else if (decodeURIComponent(req.url) === `/${FILE}`) {
    res.writeHead(200, { 'content-type': 'application/epub+zip', 'content-length': EPUB.length }).end(EPUB);
  } else {
    res.writeHead(200, { 'content-type': 'text/html' })
      .end(`<h1>Index of /</h1><pre><a href="${encodeURIComponent(FILE)}">${FILE}</a>  27-Dec-2026 12:00  ${EPUB.length}</pre>`);
  }
}).listen(8080);
