// The Activity screen against a fake host and a minimal DOM: a queue that
// keeps itself up to date. Run with
// `node --test plugins/activity/tests/*.test.mjs`.
import { afterEach, beforeEach, mock, test } from 'node:test';
import assert from 'node:assert/strict';

import { settled, shown } from './screens.mjs';

const job = (over) => ({ plugin: 'fetcher', id: 'j1', title: 'Orbit Line', status: 'downloading', progress: 0, ...over });

let view;
let reads;
let answer;

const open = async (first, { failures = [], ...over } = {}) => {
  reads = 0;
  answer = first;
  view = await shown('palantarr-activity', {
    call: async () => {
      reads += 1;
      if (answer instanceof Error) throw answer;
      return { items: answer, failures, can_remove: true };
    },
    unanswered: (failed, name) => `didn't answer: ${failed.map((f) => name(f.plugin)).join(', ')}`,
    ...over,
  });
};
/** Every element in `node` that `is`. */
const all = (node, is) => [...(is(node) ? [node] : []), ...(node.children || []).flatMap((c) => (typeof c === 'string' ? [] : all(c, is)))];
const buttons = (text) => all(view, (n) => n.tag === 'button' && n.textContent === text);
const later = async () => {
  mock.timers.tick(3000);
  await settled();
};

beforeEach(() => mock.timers.enable({ apis: ['setTimeout'] }));
afterEach(() => {
  view.disconnectedCallback();
  mock.timers.reset();
  document.hidden = false;
});

test('an unfinished download is read again: how far it is, and why it waits', async () => {
  await open([job()]);
  const row = view._list.children[0].children[0];
  answer = [job({ progress: 40, error: 'upstream returned HTTP 502; trying again in 30 s' })];
  await later();
  assert.match(view.textContent, /40%/);
  assert.match(view.textContent, /trying again in 30 s/);
  assert.equal(view._list.children[0].children[0], row, 'the same row, so its button keeps the focus');
});

test('a finished download says what was left out of it, not as an error', async () => {
  await open([job({ status: 'completed', progress: 100, note: 'Some parts may be missing' })]);
  const [said] = all(view, (n) => n.textContent === 'Some parts may be missing' && !(n.children || []).some((c) => c.textContent));
  assert.ok(said, view.textContent);
  assert.doesNotMatch(said.className || said.attrs?.class || '', /text-err/);
});

test('a finished queue is left alone', async () => {
  await open([job({ status: 'completed', progress: 100 }), job({ id: 'j2', status: 'failed' })]);
  await later();
  assert.equal(reads, 1);
});

test('an empty queue says so, and one that empties does too', async () => {
  await open([job()]);
  answer = [];
  await later();
  assert.match(view.textContent, /No downloads right now/);
});

test('a page out of sight waits until it is seen', async () => {
  await open([job()]);
  document.hidden = true;
  await later();
  assert.equal(reads, 1);
  document.hidden = false;
  await later();
  assert.equal(reads, 2);
});

test('a read that fails keeps what was shown, says so, and is tried again', async () => {
  await open([job()]);
  answer = new Error('offline');
  await later();
  assert.match(view.textContent, /Orbit Line/);
  assert.match(view.textContent, /offline/);
  answer = [job({ progress: 70 })];
  await later();
  assert.match(view.textContent, /70%/);
  assert.doesNotMatch(view.textContent, /offline/);
});

test('a screen left stops reading', async () => {
  await open([job()]);
  view.disconnectedCallback();
  await later();
  assert.equal(reads, 1);
});

test('the count says how many there are of each, a failed or finished one never as active', async () => {
  const of = (...statuses) => statuses.map((status, i) => job({ id: `j${i}`, plugin: i % 2 ? 'other' : 'fetcher', status }));
  await open(of('downloading'));
  assert.equal(view._count.textContent, '1 downloading');
  const many = of('failed', 'stalled', 'downloading', 'importing', 'paused', 'queued', 'queued', 'completed');
  for (const [items, said] of [
    [of('failed'), '1 failed'],
    [many, '1 failed, 1 stalled, 1 downloading, 1 importing, 1 paused, 2 waiting, 1 finished'],
    [[], ''],
  ]) {
    view.palantarr.call = async () => ({ items });
    await view.draw(true);
    assert.equal(view._count.textContent, said);
  }
});

test("nothing downloading isn't said of a plugin that didn't answer", async () => {
  await open([]);
  assert.match(view.textContent, /No downloads right now\./);
  view.disconnectedCallback();
  await open([], { failures: [{ plugin: 'other', error: 'timeout' }] });
  assert.match(view.textContent, /didn't answer: The other one/);
  assert.match(view.textContent, /No downloads from the plugins that answered\./);
});

test('a failed download says why, or that its client gives no reason', async () => {
  await open([job({ status: 'failed', error: 'no seeds' }), job({ id: 'j2', plugin: 'other', status: 'failed' })]);
  assert.match(view.textContent, /no seeds/);
  assert.match(view.textContent, /The other one gives no reason/);
  assert.equal(view.textContent.match(/gives no reason/g).length, 1);
});

test('a row names its plugin and media type, and the time left only while it downloads', async () => {
  await open([job({ media_type: 'movie', eta_secs: 90 }), job({ id: 'j2', plugin: 'gone', status: 'paused', eta_secs: 3600 })]);
  assert.match(view.textContent, /Films · 1m left/);
  assert.match(view.textContent, /Fetcher/);
  assert.match(view.textContent, /gone/, 'one with no name known goes by its id');
  assert.equal(view.textContent.match(/ left/g).length, 1);
});

test('only what its plugin can remove has a Remove, asked of that plugin', async () => {
  const asked = [];
  const items = [job({ id: '7', plugin: 'other', media_type: 'movie' }), job({ removable: true, media_type: 'movie' })];
  const told = [];
  await open(items, {
    call: async (method, path, sent) => { if (path !== 'queue') asked.push([method, path, sent.body]); return { items, can_remove: true }; },
    toast: (text) => told.push(text),
  });
  const [remove, ...more] = buttons('Remove');
  assert.equal(more.length, 0, "the SDK says nothing of one that can't be");
  await remove.attrs.onclick();
  assert.deepEqual(asked, [['POST', 'queue/remove', { plugin: 'fetcher', id: 'j1', delete_files: false, media_type: 'movie' }]]);
  assert.deepEqual(told, ['Removed Orbit Line']);
});

test('a download several plugins list says which others, by name', async () => {
  await open([job({ client: 'fetcher', listed_by: ['other', 'gone'] })]);
  assert.match(view.textContent, /Fetcher · also in The other one, gone/);
});
