// A plugin taking over what another kept. Run with
// `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { replacedSays, takeOverPanel } from '../lib/take-over.js';

class FakeNode {
  constructor(tag) { Object.assign(this, { tag, on: {}, children: [], className: '', textContent: '' }); }
  setAttribute() {}
  addEventListener(k, f) { this.on[k] = f; }
  append(...c) { this.children.push(...c); }
  replaceChildren(...c) { this.children = c; }
  all() { return [this, ...this.children.flatMap((c) => (c.all ? c.all() : []))]; }
  get text() { return this.textContent + this.children.map((c) => (typeof c === 'string' ? c : c.text)).join(''); }
}
globalThis.document = { createElement: (tag) => new FakeNode(tag) };

const songs = { plugin: 'songs', name: 'Songs', documents: 1200, running: false };

/** The panel while `there` is there to take, answering `agreed`. */
async function panel(there, { agreed = true, take } = {}) {
  const [took, told] = [[], []];
  const box = takeOverPanel('Tunes', {
    read: async () => ({ plugins: there }),
    take: take || (async (plugin) => { took.push(plugin); return there.pop(); }),
    confirm: async () => agreed,
    toast: (m, bad) => told.push([m, !!bad]),
  });
  await box.ready;
  const press = (text) => box.all().find((n) => n.tag === 'button' && n.text === text).on.click();
  return { box, took, told, press };
}

test('with nothing to take over nothing is shown', async () => {
  assert.equal((await panel([])).box.children.length, 0);
});

test('all of it moves once the admin says so', async () => {
  const no = await panel([{ ...songs }], { agreed: false });
  await no.press('Take over from Songs');
  assert.deepEqual(no.took, []);
  const yes = await panel([{ ...songs }]);
  assert.match(yes.box.text, /Songs keeps 1.?200 documents that Tunes can take over\./);
  await yes.press('Take over from Songs');
  assert.deepEqual(yes.took, ['songs']);
  assert.match(yes.told[0][0], /^Tunes: took over 1.?200 documents from Songs$/);
  assert.equal(yes.box.children.length, 0, 'nothing is left to');
});

test('one still running is stopped first', async () => {
  assert.equal(replacedSays('Tunes', { ...songs, documents: 1, running: true }),
    'Songs keeps 1 document that Tunes can take over, once Songs is stopped.');
  const { box } = await panel([{ ...songs, running: true }]);
  assert.equal(box.all().some((n) => n.tag === 'button' && /Take over/.test(n.text)), false);
});

test("why it wasn't is said, and it can be tried again", async () => {
  const { box, told, press } = await panel([{ ...songs }], { take: async () => { throw new Error('both keep plays/one'); } });
  await press('Take over from Songs');
  assert.deepEqual(told, [['Nothing was moved: both keep plays/one', true]]);
  assert.match(box.text, /Take over from Songs/);
});
