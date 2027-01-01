// Whether a viewer with threads can open here, and its frame:
// run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { frameDocument } from '../lib/frame-policy.js';
import { askAgain, threadsMissing } from '../lib/threads.js';
import { openInOrder } from '../lib/viewers.js';

const desktop = { userAgent: 'Mozilla/5.0 (X11; Linux x86_64) Chrome/159.0.0.0' };
const here = { secure: true, nav: desktop, ask: async () => true };
const fast = { plugin: 'a', id: 'fast', threads: true };

test('threads need an approval, a secure address, a desktop and a browser that isolates', async () => {
  const why = (approved, env) => { askAgain(); return threadsMissing(fast, approved, { ...here, ...env }); };
  assert.equal(await why(['a:fast'], {}), null);
  assert.equal(await threadsMissing({ ...fast, source: { plugin: 'b' } }, ['a:fast'], here), null, 'whichever copy it opens');
  assert.match(await why([], {}), /an admin hasn't approved/);
  assert.match(await why(undefined, {}), /an admin hasn't approved/, 'an older server says nothing of them');
  assert.match(await why(['b:fast', 'a:slow'], {}), /an admin hasn't approved/);
  assert.match(await why(['a:fast'], { secure: false }), /https/);
  for (const nav of [{ userAgent: 'Mozilla/5.0 (Linux; Android 16; Pixel) Chrome/159' }, { userAgent: '', userAgentData: { platform: 'Android' } }]) {
    assert.match(await why(['a:fast'], { nav, ask: () => assert.fail('not asked') }), /Android/);
  }
  assert.match(await why(['a:fast'], { ask: async () => false }), /this browser can't/);
});

test('the browser is asked once', async () => {
  askAgain();
  let times = 0;
  const env = { ...here, ask: async () => { times += 1; return true; } };
  await threadsMissing(fast, ['a:fast'], env);
  await threadsMissing(fast, ['a:fast'], env);
  assert.equal(times, 1);
});

test("one whose threads can't be had is passed over for the next", async () => {
  const opened = [];
  const next = { plugin: 'a', id: 'plain' };
  const available = async (v) => { const missing = await threadsMissing(v, [], here); return { available: !missing, missing }; };
  const { opened: which, skipped } = await openInOrder([fast, next], { available, open: async (v) => opened.push(v.id) });
  assert.deepEqual([which, opened], [next, ['plain']]);
  assert.match(skipped[0].missing, /approved/);
});

test("a frame's document has a second address, for threads, wherever the page is", () => {
  assert.equal(frameDocument('https://p.example/'), 'https://p.example/frame.html');
  assert.equal(frameDocument('https://p.example/f/kids/', true), 'https://p.example/f/kids/frame-threads.html');
});
