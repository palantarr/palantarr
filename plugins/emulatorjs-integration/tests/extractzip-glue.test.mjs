// The ZIP worker EmulatorJS unpacks its cores with, run as the worker it is:
// a classic script answering one message, ui/extractzip-glue.js with the
// shared zip.js's declarations in scope (src/lib.rs serves the two as one).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { deflateRawSync } from 'node:zlib';
import vm from 'node:vm';

import * as zipJs from '../../../crates/zip-js/zip.js';

const source = readFileSync(new URL('../ui/extractzip-glue.js', import.meta.url), 'utf8');

/** A ZIP of `files` ({ name, bytes, method }), compressed by `method`
 *  (0 stored, 8 deflated; any other is written as given). */
function zip(files) {
  const locals = [];
  const centrals = [];
  let offset = 0;
  for (const { name, bytes, method = 0 } of files) {
    const nameBytes = Buffer.from(name, 'utf8');
    const payload = method === 8 ? deflateRawSync(bytes) : Buffer.from(bytes);
    const lh = Buffer.alloc(30);
    lh.writeUInt32LE(0x04034b50, 0);
    lh.writeUInt16LE(method, 8);
    lh.writeUInt32LE(payload.length, 18);
    lh.writeUInt16LE(nameBytes.length, 26);
    const ch = Buffer.alloc(46);
    ch.writeUInt32LE(0x02014b50, 0);
    ch.writeUInt16LE(method, 10);
    ch.writeUInt32LE(payload.length, 20);
    ch.writeUInt16LE(nameBytes.length, 28);
    ch.writeUInt32LE(offset, 42);
    locals.push(lh, nameBytes, payload);
    centrals.push(ch, nameBytes);
    offset += 30 + nameBytes.length + payload.length;
  }
  const cd = Buffer.concat(centrals);
  const eocd = Buffer.alloc(22);
  eocd.writeUInt32LE(0x06054b50, 0);
  eocd.writeUInt16LE(files.length, 10);
  eocd.writeUInt32LE(cd.length, 12);
  eocd.writeUInt32LE(offset, 16);
  return new Uint8Array(Buffer.concat([...locals, cd, eocd]));
}

/** What the worker posts for `bytes`, and what it logs as errors. */
async function run(bytes) {
  const posted = [];
  const errors = [];
  const self = { postMessage: (m) => posted.push({ ...m }) }; // in this realm, to compare
  vm.runInNewContext(source, {
    ...zipJs, self, DecompressionStream, Response, Blob, TextDecoder, DataView, Uint8Array, Math, Error,
    console: { error: (...a) => errors.push(a.join(' ')) },
  });
  await self.onmessage({ data: bytes });
  return { posted, errors };
}

test('stored and deflated files are posted, then done', async () => {
  const { posted, errors } = await run(zip([
    { name: 'core.wasm', bytes: Buffer.from('WASM'), method: 0 },
    { name: 'core.js', bytes: Buffer.from('JS'.repeat(50)), method: 8 },
  ]));
  const files = posted.filter((m) => m.t === 2).map((m) => [m.file, Buffer.from(m.data).toString()]);
  assert.deepEqual(files, [['core.wasm', 'WASM'], ['core.js', 'JS'.repeat(50)]]);
  assert.deepEqual(posted.at(-1), { t: 1 });
  assert.deepEqual(errors, []);
});

test('an unknown compression method is an error, never its raw bytes', async () => {
  const { posted, errors } = await run(zip([{ name: 'core.wasm', bytes: Buffer.from('LZMA'), method: 14 }]));
  assert.equal(posted.filter((m) => m.t === 2).length, 0);
  assert.deepEqual(posted.at(-1), { t: 1 }, 'done, so EmulatorJS reports the missing file instead of waiting');
  assert.match(errors.join('\n'), /method 14/);
});

test('a corrupt deflate stream is logged, and the worker still finishes', async () => {
  const bad = zip([{ name: 'core.wasm', bytes: Buffer.from('x'), method: 0 }]);
  // Mark it deflated: its one stored byte is no deflate stream.
  bad[8] = 8;
  bad[bad.length - 22 - 46 - 9 + 10] = 8;
  const { posted, errors } = await run(bad);
  assert.equal(posted.filter((m) => m.t === 2).length, 0);
  assert.deepEqual(posted.at(-1), { t: 1 });
  assert.equal(errors.length, 1);
});

test('no archive at all is logged, and the worker still finishes', async () => {
  const { posted, errors } = await run(new Uint8Array(10));
  assert.deepEqual(posted, [{ t: 1 }]);
  assert.match(errors.join('\n'), /not a ZIP/);
});
