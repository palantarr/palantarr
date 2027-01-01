// A framed screen's host call across postMessage, where a function can't
// go: its progress callback is sent as a mark, and the shell calls the host
// with a reporter in its place.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { PROGRESS, shellArgs } from '../lib/frame-calls.js';

test('the progress mark becomes the reporter, and the other arguments pass as they came', () => {
  const report = () => {};
  assert.deepEqual(shellArgs(['data/core.wasm', { [PROGRESS]: true }], report), ['data/core.wasm', report]);
  assert.deepEqual(shellArgs(['a', { b: 1 }]), ['a', { b: 1 }]);
});

test('anything but a list of arguments is none', () => {
  assert.deepEqual(shellArgs(undefined, () => {}), []);
  assert.deepEqual(shellArgs('x', () => {}), []);
});

test('a mark that is not exactly the mark is data', () => {
  assert.deepEqual(shellArgs([{ [PROGRESS]: 'yes' }], () => {}), [{ [PROGRESS]: 'yes' }]);
});
