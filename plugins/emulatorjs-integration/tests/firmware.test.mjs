import { test } from 'node:test';
import assert from 'node:assert/strict';

import { readFirmware } from '../ui/firmware.js';
import { bytesToBase64, base64ToBytes } from '../ui/keep.js';

/** A server holding `files` (name → bytes), given `part` bytes at a time. */
const server = (files, part) => ({
  asked: [],
  async call(method, path, { query }) {
    this.asked.push(`${method} ${path} ${query.from}`);
    const bytes = files[path];
    return { size: bytes.length, data: bytesToBase64(bytes.slice(query.from, query.from + part)) };
  },
});

test('each file is read whole, in parts, where the core looks for it', async () => {
  const host = server({ 'firmware/a/one.rom': Uint8Array.of(1, 2, 3, 4, 5), 'firmware/a/two.rom': Uint8Array.of(9) }, 2);
  const said = [];
  const files = await readFirmware(host, base64ToBytes, 'a', ['one.rom', 'two.rom'], (name, got, size) => said.push([name, got, size]));
  assert.deepEqual(files, { '/one.rom': Uint8Array.of(1, 2, 3, 4, 5), '/two.rom': Uint8Array.of(9) });
  assert.deepEqual(said, [['one.rom', 2, 5], ['one.rom', 4, 5], ['one.rom', 5, 5], ['two.rom', 1, 1]]);
});

test('none is asked for where there is none', async () => {
  assert.deepEqual(await readFirmware(server({}, 1), base64ToBytes, 'a', []), {});
});

test('one cut short as it is read is said, not given to the core', async () => {
  const host = { call: async (m, p, { query }) => ({ size: 4, data: query.from ? '' : bytesToBase64(Uint8Array.of(1)) }) };
  await assert.rejects(readFirmware(host, base64ToBytes, 'a', ['one.rom']), /one\.rom/);
});
