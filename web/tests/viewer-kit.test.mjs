// The viewer kit in lib/el.js: what every viewer screen (a player, a reader,
// an emulator) shows while it loads and when it fails, and how it fetches
// with live progress. Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

// Just enough of a document: elements with attributes, listeners and
// children, and a head to put styles in.
class FakeNode {
  constructor(tag) {
    Object.assign(this, { tag, attributes: {}, listeners: {}, children: [], className: '', textContent: '', dataset: {} });
  }
  setAttribute(k, v) { this.attributes[k] = String(v); }
  removeAttribute(k) { delete this.attributes[k]; if (k in this) delete this[k]; }
  addEventListener(k, f) { this.listeners[k] = f; }
  append(...c) { this.children.push(...c); }
}
const head = {
  children: [],
  append(n) { this.children.push(n); },
  querySelector(sel) {
    const id = /data-plugin="([^"]+)"/.exec(sel)[1];
    return this.children.find((n) => n.dataset.plugin === id) || null;
  },
};
globalThis.document = { createElement: (tag) => new FakeNode(tag), head };

const { viewerLoading, failed, fetchStart, fetchWithProgress, readWithProgress, injectStyle, progressSaver, savedProgress, HOST_HELPERS } = await import('../lib/el.js');

/** All the text under `n`. */
const text = (n) => (typeof n === 'string' ? n : n.textContent + n.children.map(text).join(''));

test('a loading view names its step, then live bytes and percent', () => {
  const loading = viewerLoading('Fetching assets…');
  assert.equal(loading.node.className, 'viewer-loading');
  const [step, bar, detail] = loading.node.children;
  assert.equal(step.textContent, 'Fetching assets…');
  assert.equal(bar.className, 'viewer-progress');

  loading.update('Downloading PDF…', 512 * 1024, 2 * 1024 * 1024);
  assert.equal(step.textContent, 'Downloading PDF…');
  assert.deepEqual([bar.value, bar.max], [512 * 1024, 2 * 1024 * 1024]);
  assert.equal(detail.textContent, '512 KiB / 2.0 MiB (25%)');

  loading.update(null, 3 * 1024 * 1024, 0);
  assert.equal(step.textContent, 'Downloading PDF…', 'no step keeps the last one');
  assert.equal(bar.value, undefined, 'no total: the bar is indeterminate');
  assert.equal(detail.textContent, '3.0 MiB received…');

  loading.update('Opening…');
  assert.equal(detail.textContent, '');
});

test('a failure is logged, shown with its reason, and offers Retry', () => {
  const logged = [];
  const orig = console.error;
  console.error = (...a) => logged.push(a);
  let retried = 0;
  try {
    const err = new Error('HTTP 502');
    const box = failed('Could not open document', err, () => { retried += 1; });
    assert.match(box.className, /\bviewer-error\b/);
    assert.match(box.className, /\bnotice\b/);
    assert.match(text(box), /Could not open document: HTTP 502/);
    const retry = box.children.find((c) => c.tag === 'button');
    assert.equal(retry.textContent, 'Retry');
    retry.listeners.click();
    assert.equal(retried, 1);
    assert.deepEqual(logged, [['Could not open document:', err]]);
  } finally {
    console.error = orig;
  }
});

test('a failure with nothing to retry is logged and shown without a Retry', () => {
  const orig = console.error;
  const logged = [];
  console.error = (...a) => logged.push(a);
  try {
    const box = failed("Couldn't load the queue", new Error('HTTP 500'));
    assert.match(text(box), /Couldn't load the queue: HTTP 500/);
    assert.equal(box.children.find((c) => c.tag === 'button'), undefined);
    assert.equal(logged.length, 1);
  } finally {
    console.error = orig;
  }
});

/** A response streaming `chunks`, with a content-length when `sized`. */
function streamed(chunks, { status = 200, sized = true } = {}) {
  const total = chunks.reduce((n, c) => n + c.length, 0);
  return new Response(new ReadableStream({
    start(c) { for (const ch of chunks) c.enqueue(new Uint8Array(ch)); c.close(); },
  }), { status, headers: sized ? { 'content-length': String(total) } : {} });
}

test('a body is read chunk by chunk, each reported as it arrives', async () => {
  const seen = [];
  const out = await readWithProgress(streamed([[1, 2], [3], [4, 5, 6]]), (loaded, total) => seen.push([loaded, total]));
  assert.deepEqual([...out], [1, 2, 3, 4, 5, 6]);
  assert.deepEqual(seen, [[2, 6], [3, 6], [6, 6]]);
  const unsized = [];
  await readWithProgress(streamed([[1], [2]], { sized: false }), (loaded, total) => unsized.push([loaded, total]));
  assert.deepEqual(unsized, [[1, 0], [2, 0]], 'no length: the total is unknown');
});

test('a fetch with progress passes its init, and refuses a failed answer', async () => {
  const orig = globalThis.fetch;
  const asked = [];
  try {
    globalThis.fetch = async (url, init) => { asked.push([url, init]); return streamed([[9, 9]]); };
    const out = await fetchWithProgress('/x', () => {}, { headers: { Range: 'bytes=0-1' } });
    assert.deepEqual([...out], [9, 9]);
    assert.deepEqual(asked, [['/x', { headers: { Range: 'bytes=0-1' } }]]);
    globalThis.fetch = async () => streamed([], { status: 404 });
    await assert.rejects(fetchWithProgress('/gone'), /HTTP 404/);
  } finally {
    globalThis.fetch = orig;
  }
});

test("a file's first bytes are asked for alone, and no more is read of a server that gives it all", async () => {
  const orig = globalThis.fetch;
  const asked = [];
  let left = 0;
  const endless = () => new Response(new ReadableStream({
    pull(to) { to.enqueue(new Uint8Array([1, 2, 3])); },
    cancel() { left += 1; },
  }));
  try {
    globalThis.fetch = async (url, init) => { asked.push([url, init.headers.Range]); return endless(); };
    assert.deepEqual([...await fetchStart('/x', 4)], [1, 2, 3, 1]);
    assert.deepEqual([asked, left], [[['/x', 'bytes=0-3']], 1]);
    globalThis.fetch = async () => streamed([[7], [8]]);
    assert.deepEqual([...await fetchStart('/short', 4)], [7, 8], 'a file shorter than that is all of it');
    globalThis.fetch = async () => streamed([], { status: 404 });
    await assert.rejects(fetchStart('/gone', 4), /HTTP 404/);
  } finally {
    globalThis.fetch = orig;
  }
});

test("a screen's style goes in once, whoever asks", () => {
  injectStyle('some-plugin', '.a { color: red; }');
  injectStyle('some-plugin', '.a { color: blue; }');
  const mine = head.children.filter((n) => n.dataset.plugin === 'some-plugin');
  assert.equal(mine.length, 1);
  assert.equal(mine[0].tag, 'style');
  assert.equal(mine[0].textContent, '.a { color: red; }');
});

test('a progress save that fails says so once, until one succeeds again', async () => {
  const outcomes = [false, false, true, false];
  const told = [];
  const orig = console.error;
  console.error = () => {};
  try {
    const save = progressSaver(async () => { if (!outcomes.shift()) throw new Error('offline'); }, (msg) => told.push(msg));
    for (let i = 0; i < 4; i += 1) await save({ cursor: String(i) });
  } finally {
    console.error = orig;
  }
  assert.deepEqual(told, ['Could not save your progress: offline', 'Could not save your progress: offline']);
});

test('a viewer whose progress cannot be read never saves over it, and says so with a Retry', async () => {
  const orig = console.error;
  console.error = () => {};
  let retried = 0;
  let saved;
  try {
    saved = await savedProgress(async () => { throw new Error('offline'); }, () => { retried += 1; });
  } finally {
    console.error = orig;
  }
  assert.deepEqual(saved.items, []);
  assert.equal(saved.saving, false, 'nothing saved over a place it could not read');
  assert.match(text(saved.notice), /saved place.*offline/i);
  const retry = saved.notice.children.find((c) => c.tag === 'button');
  retry.listeners.click();
  assert.equal(retried, 1);

  const read = await savedProgress(async () => ({ items: [{ cursor: '7' }] }), () => {});
  assert.deepEqual(read, { items: [{ cursor: '7' }], saving: true, notice: null });
});

test('every viewer helper is on the host API, in the app and in a frame alike', () => {
  for (const f of [viewerLoading, failed, fetchStart, fetchWithProgress, readWithProgress, injectStyle, progressSaver, savedProgress]) {
    assert.ok(Object.values(HOST_HELPERS).includes(f), f.name);
  }
});
