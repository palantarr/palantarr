// A user's data taken away and brought back: run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { cameOfIt, inIt, outcome, sendParts } from '../lib/my-data.js';

const file = (size) => ({ size, slice: (from, to) => ({ from, to: Math.min(to, size) }) });

test('a file is sent in parts a proxy takes, each from where the last ended', async () => {
  const [sent, asked, shown] = [{ at: 0 }, [], []];
  await sendParts(file(1200000), sent, async (part, at, size) => {
    asked.push([part.from, at, size]);
    assert.ok(part.to - part.from <= 1024 * 1024);
    return { got: part.to };
  }, (n) => shown.push(n));
  assert.deepEqual(asked, [[0, 0, 1200000], [524288, 524288, 1200000], [1048576, 1048576, 1200000]]);
  assert.deepEqual(shown, [524288, 1048576, 1200000]);
});

test('one that failed goes on from there, and one the server has otherwise begins again', async () => {
  const sent = { at: 0 };
  const failing = (status) => async (part, at) => {
    if (at) throw Object.assign(new Error('no'), { status });
    return { got: part.to };
  };
  await assert.rejects(sendParts(file(1000000), sent, failing(502), () => {}), /no/);
  assert.equal(sent.at, 524288);
  await assert.rejects(sendParts(file(1000000), sent, failing(409), () => {}), /no/);
  assert.equal(sent.at, 0);
});

test('what came of it is the last line, and a stop is an error', () => {
  const brought = { line: 'brought', added: 2, there: 1, both: 0 };
  assert.equal(outcome([{ line: 'step' }, brought]), brought);
  assert.equal(cameOfIt(brought), '2 brought back. 1 here already, or changed or removed here since.');
  assert.throws(() => outcome([{ line: 'failed', error: 'cut short' }]), /cut short/);
  assert.throws(() => outcome([{ line: 'step' }]), /stopped/);
});

test('what there is is said in words, only what there is', () => {
  assert.equal(inIt({ settings: 1, places: 2, tags: 0, documents: 0, files: 0, bytes: 2048 }), '1 setting, 2 places you got to: about 2 KiB.');
  assert.equal(inIt({ settings: 0, bytes: 0 }), 'Nothing is kept for you here yet.');
});
