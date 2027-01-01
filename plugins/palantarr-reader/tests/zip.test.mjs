// The one ZIP reader the reader and the emulator share (palantarr-zip-js's
// zip.js): parsing, inflating, and reading in memory or by HTTP Range.
import test from 'node:test';
import assert from 'node:assert/strict';
import { deflateRawSync } from 'node:zlib';
import {
  inflateEntry,
  localDataStart,
  openRemoteZip,
  openZip,
  parseCentralDirectory,
  parseEocd,
} from '../../../crates/zip-js/zip.js';

/** The host's `readWithProgress`, as the contract has it
 *  (docs/developing/plugins/ui-and-contributions.md): a body's bytes. */
async function readWithProgress(response, onProgress = () => {}) {
  const bytes = new Uint8Array(await response.arrayBuffer());
  onProgress(bytes.length, bytes.length);
  return bytes;
}

const text = (bytes) => new TextDecoder().decode(bytes);

/** Builds a minimal valid ZIP archive buffer (method 0 Store or 8 Deflate). */
function buildZip(files) {
  const locals = [];
  const centrals = [];
  let offset = 0;
  for (const { name, content, deflate = false, localExtra = 0 } of files) {
    const nameBytes = Buffer.from(name, 'utf8');
    const raw = Buffer.from(content);
    const payload = deflate ? deflateRawSync(raw) : raw;
    const method = deflate ? 8 : 0;

    const lh = Buffer.alloc(30);
    lh.writeUInt32LE(0x04034b50, 0);
    lh.writeUInt16LE(20, 4);
    lh.writeUInt16LE(method, 8);
    lh.writeUInt32LE(payload.length, 18);
    lh.writeUInt32LE(raw.length, 22);
    lh.writeUInt16LE(nameBytes.length, 26);
    lh.writeUInt16LE(localExtra, 28);
    const extra = Buffer.alloc(localExtra, 0x41);
    locals.push(lh, nameBytes, extra, payload);

    const ch = Buffer.alloc(46);
    ch.writeUInt32LE(0x02014b50, 0);
    ch.writeUInt16LE(20, 4);
    ch.writeUInt16LE(20, 6);
    ch.writeUInt16LE(method, 10);
    ch.writeUInt32LE(payload.length, 20);
    ch.writeUInt32LE(raw.length, 24);
    ch.writeUInt16LE(nameBytes.length, 28);
    ch.writeUInt32LE(offset, 42);
    centrals.push(ch, nameBytes);
    offset += lh.length + nameBytes.length + extra.length + payload.length;
  }
  const cdBuf = Buffer.concat(centrals);
  const eocd = Buffer.alloc(22);
  eocd.writeUInt32LE(0x06054b50, 0);
  eocd.writeUInt16LE(files.length, 8);
  eocd.writeUInt16LE(files.length, 10);
  eocd.writeUInt32LE(cdBuf.length, 12);
  eocd.writeUInt32LE(offset, 16);
  return new Uint8Array(Buffer.concat([...locals, cdBuf, eocd]));
}

test('the EOCD and central directory are read, and stored and deflated entries extracted', async () => {
  const zip = buildZip([
    { name: 'page10.jpg', content: 'TEN', deflate: false },
    { name: 'page2.jpg', content: 'TWO-COMPRESSED', deflate: true, localExtra: 5 },
  ]);
  const eocd = parseEocd(zip);
  assert.equal(eocd.totalEntries, 2);
  const entries = parseCentralDirectory(zip.subarray(eocd.cdOffset, eocd.cdOffset + eocd.cdSize));
  assert.deepEqual(entries.map((e) => [e.name, e.method]), [['page10.jpg', 0], ['page2.jpg', 8]]);

  /** An entry's bytes, read straight from the archive in memory. */
  const read = (e) => {
    const start = e.localOffset + localDataStart(zip.subarray(e.localOffset, e.localOffset + 30), e.name);
    return inflateEntry(zip.subarray(start, start + e.compSize), e);
  };
  assert.equal(text(await read(entries[0])), 'TEN');
  assert.equal(text(await read(entries[1])), 'TWO-COMPRESSED');
});

test('an archive in memory opens to its entries, each read with its progress', async () => {
  const zip = buildZip([
    { name: 'a/', content: '' },
    { name: 'a/core.wasm', content: 'WASM'.repeat(30), deflate: true, localExtra: 9 },
  ]);
  const archive = openZip(zip);
  assert.equal(archive.totalSize, zip.byteLength);
  assert.deepEqual(archive.entries.map((e) => e.name), ['a/', 'a/core.wasm']);
  const seen = [];
  assert.equal(text(await archive.readEntry(archive.entries[1], (l, t) => seen.push([l, t]))), 'WASM'.repeat(30));
  assert.deepEqual(seen, [[archive.entries[1].compSize, archive.entries[1].compSize]]);
});

test('no EOCD in the last 65,557 bytes is not a ZIP, and a short central directory is an error', () => {
  assert.throws(() => openZip(new Uint8Array(10)), /not a ZIP/);
  const far = new Uint8Array(70000);
  far.set(buildZip([{ name: 'x', content: 'x' }]));
  assert.throws(() => parseEocd(far), /not a ZIP/, 'an EOCD is at most a comment from the end');
  const short = buildZip([{ name: 'a', content: 'A' }, { name: 'b', content: 'B' }]);
  // The second directory record's signature, broken: the directory stops at one.
  const eocd = parseEocd(short);
  short[eocd.cdOffset + 47] = 0;
  assert.throws(() => openZip(short), /1 of 2 entries/);
});

test('an unknown compression method or a bad local header is an error, not bytes', async () => {
  await assert.rejects(inflateEntry(new Uint8Array([1]), { name: 'a.jpg', method: 12 }), /method 12/);
  assert.throws(() => localDataStart(new Uint8Array(30), 'a.jpg'), /local header/);
});

/** A server for `zip` answering Range requests with 206, or 200 for
 *  ranges past the first `rangedUpTo` requests. Records each Range asked. */
function rangeServer(zip, { rangedUpTo = Infinity } = {}) {
  const asked = [];
  const fetch = async (_url, init = {}) => {
    const range = init.headers && init.headers.Range;
    asked.push(range);
    if (!range || asked.length > rangedUpTo) return new Response(zip, { status: 200, headers: { 'content-length': String(zip.length) } });
    const suffix = /^bytes=-(\d+)$/.exec(range);
    const [start, end] = suffix
      ? [Math.max(0, zip.length - Number(suffix[1])), zip.length - 1]
      : range.slice(6).split('-').map(Number);
    const body = zip.slice(start, Math.min(end, zip.length - 1) + 1);
    return new Response(body, {
      status: 206,
      headers: { 'content-range': `bytes ${start}-${start + body.length - 1}/${zip.length}`, 'content-length': String(body.length) },
    });
  };
  return { fetch, asked };
}

test('a remote entry reads exactly its payload, whatever its name or extra field', async () => {
  // A non-ASCII name is more bytes than characters; a long extra field
  // runs past any guess of the header's size.
  const zip = buildZip([
    { name: 'ページ01.jpg', content: 'FIRST-PAGE', deflate: true, localExtra: 700 },
    { name: 'ページ02.jpg', content: 'SECOND', deflate: false, localExtra: 3 },
  ]);
  const server = rangeServer(zip);
  const orig = globalThis.fetch;
  globalThis.fetch = server.fetch;
  try {
    const archive = await openRemoteZip('/book.cbz', { readWithProgress });
    const pages = archive.entries;
    assert.deepEqual(pages.map((p) => p.name), ['ページ01.jpg', 'ページ02.jpg']);
    const seen = [];
    const first = await archive.readEntry(pages[0], (loaded, total) => seen.push([loaded, total]));
    assert.equal(text(first), 'FIRST-PAGE');
    assert.equal(text(await archive.readEntry(pages[1])), 'SECOND');
    assert.deepEqual(seen.at(-1), [pages[0].compSize, pages[0].compSize], 'the payload, reported to the entry');
    const payload = server.asked.at(-1).slice(6).split('-').map(Number);
    assert.equal(payload[1] - payload[0] + 1, pages[1].compSize, 'only the payload is fetched');
  } finally {
    globalThis.fetch = orig;
  }
});

test('a ranged read answered whole is refused, not misread', async () => {
  const zip = buildZip([{ name: 'p1.jpg', content: 'X'.repeat(70000) }]);
  const orig = globalThis.fetch;
  globalThis.fetch = rangeServer(zip, { rangedUpTo: 1 }).fetch;
  try {
    const archive = await openRemoteZip('/big.cbz', { readWithProgress });
    await assert.rejects(archive.readEntry(archive.entries[0]), /HTTP 200/);
  } finally {
    globalThis.fetch = orig;
  }
});

test('an upstream without Range support is downloaded whole, once, and read from memory', async () => {
  const zip = buildZip([{ name: 'OEBPS/ch1.xhtml', content: '<p>one</p>', deflate: true }]);
  const server = rangeServer(zip, { rangedUpTo: 0 });
  const orig = globalThis.fetch;
  globalThis.fetch = server.fetch;
  try {
    const steps = [];
    const archive = await openRemoteZip('/book.epub', { readWithProgress, onProgress: (p) => steps.push(p.step) });
    assert.equal(archive.totalSize, zip.byteLength);
    assert.equal(text(await archive.readEntry(archive.entries[0])), '<p>one</p>');
    assert.equal(server.asked.length, 1, 'one request, answered whole');
    assert.ok(steps.includes('Downloading archive…'));
  } finally {
    globalThis.fetch = orig;
  }
});
