// The QR codes made here (invite/qr.js), against the standard's worked
// vectors and read back by the reader the app scans with (vendor/jsqr).
// Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { dataCodewords, errorCorrection, formatBits, qrRows, versionBits } from '../invite/qr.js';
import jsQR from '../vendor/jsqr/jsQR.js';

const SCALE = 3;
const QUIET = 4;

/** What the app's reader makes of `rows`, drawn as a camera would see them. */
function readBack(rows) {
  const size = (rows.length + 2 * QUIET) * SCALE;
  const dark = (p) => rows[Math.floor(p / size / SCALE) - QUIET]?.[Math.floor((p % size) / SCALE) - QUIET];
  const picture = Uint8ClampedArray.from({ length: size * size * 4 }, (_, i) => (i % 4 !== 3 && dark(Math.floor(i / 4)) ? 0 : 255));
  return jsQR(picture, size, size)?.data;
}

test('error correction, format and version match the published ones', () => {
  const helloWorld = [32, 91, 11, 120, 209, 114, 220, 77, 67, 64, 236, 17, 236, 17, 236, 17];
  assert.deepEqual(errorCorrection(helloWorld, 10), [196, 35, 39, 119, 235, 215, 231, 226, 93, 23]);
  const bits = (n, width) => n.toString(2).padStart(width, '0');
  assert.equal(bits(formatBits(0), 15), '101010000010010');
  assert.equal(bits(formatBits(5), 15), '100000011001110');
  assert.equal(bits(versionBits(7), 18), '000111110010010100');
});

test('data is the mode, the length, the bytes, and padding', () => {
  assert.deepEqual(dataCodewords([0x61], 1), [0x40, 0x16, 0x10, 0xec, 0x11, 0xec, 0x11, 0xec, 0x11, 0xec, 0x11, 0xec, 0x11, 0xec, 0x11, 0xec]);
});

test('every size of code reads back as what it was made of', () => {
  const link = 'https://palantarr.example.com/invite/reading?and=more&';
  const sizes = new Set();
  for (const length of [1, 14, 15, 26, 27, 42, 43, 62, 84, 106, 122, 152, 180, 181, 213]) {
    const text = link.repeat(5).slice(0, length);
    const rows = qrRows(text);
    sizes.add((rows.length - 17) / 4);
    assert.ok(rows.flat().every((d) => typeof d === 'boolean'), `${length}: every module is drawn`);
    assert.equal(readBack(rows), text, `${length} characters`);
  }
  assert.deepEqual([...sizes].sort((a, b) => a - b), [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
  assert.equal(readBack(qrRows('caf\u00e9')), 'caf\u00e9');
});

test('what is too long for a code has none', () => {
  assert.equal(qrRows('x'.repeat(214)), null);
});
