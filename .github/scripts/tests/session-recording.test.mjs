// A session's recording (crates/sdk/e2e/recording.mjs), made of what its
// player was sent. Run with `node --test .github/scripts/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync } from 'node:fs';
import { EventEmitter } from 'node:events';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { pictureList, recordSession, wav } from '../../../crates/sdk/e2e/recording.mjs';

const message = (kind, micros, data) => {
  const head = Buffer.alloc(12);
  head[0] = kind;
  head.writeBigUInt64BE(BigInt(micros), 4);
  return Buffer.concat([head, Buffer.from(data)]);
};

test('each picture is shown until the next, the last until the end', () => {
  assert.equal(pictureList([{ at: 1, name: 'a' }, { at: 1.5, name: 'b' }], 2.25), 'ffconcat version 1.0\nfile a\nduration 0.500000\nfile b\nduration 0.750000\n');
});

test('sound is at its time, silence where there is none, a run of it unbroken', () => {
  const pieces = [{ at: 0.9, data: Buffer.from([9, 9]) }, { at: 1.5, data: Buffer.from([1, 1]) }, { at: 1.61, data: Buffer.from([2, 2]) }, { at: 3, data: Buffer.from([3, 3]) }];
  const file = wav({ rate: 10, channels: 1 }, pieces, 1, 2);
  assert.equal(file.length, 44 + 20);
  assert.equal(file.readUInt32LE(24), 10);
  assert.deepEqual([...file.subarray(44)], [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 2, 2, 0, 0, 0, 0, 0, 0]);
});

test('a session is written as its pictures, their times and its sound', async () => {
  const page = Object.assign(new EventEmitter(), { addInitScript: async () => {} });
  const recording = await recordSession(page);
  const dir = join(mkdtempSync(join(tmpdir(), 'recording-')), 'out');
  assert.throws(() => recording.save(dir), /nothing was recorded/);
  const socket = new EventEmitter();
  page.emit('websocket', socket);
  for (const payload of ['{"type":"picture","codec":"jpeg"}', '{"type":"sound","codec":"pcm","rate":100,"channels":1}', message(1, 0, 'one'), message(2, 0, 'ab'), message(1, 40_000, 'two')]) {
    socket.emit('framereceived', { payload });
  }
  const { pictures, seconds } = recording.save(dir);
  assert.deepEqual([pictures, Math.round(seconds * 100)], [2, 8]);
  assert.equal(readFileSync(join(dir, '00001.jpeg'), 'utf8'), 'two');
  assert.equal(readFileSync(join(dir, 'sound.wav')).length, 44 + 16);
});
