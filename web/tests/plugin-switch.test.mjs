// A plugin that's off, in its details. Run with
// `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { switchPanel } from '../lib/plugin-switch.js';

class FakeNode {
  constructor(tag) { Object.assign(this, { tag, on: {}, children: [], className: '', textContent: '' }); }
  setAttribute() {}
  addEventListener(k, f) { this.on[k] = f; }
  append(...c) { this.children.push(...c); }
  all() { return [this, ...this.children.flatMap((c) => (c.all ? c.all() : []))]; }
  get text() { return this.textContent + this.children.map((c) => (typeof c === 'string' ? c : c.text)).join(''); }
}
globalThis.document = { createElement: (tag) => new FakeNode(tag) };

/** The panel of a plugin of `fields`, and what came of it. */
function panel(fields, given = {}) {
  const [turned, told, opened] = [[], [], []];
  const box = switchPanel({ id: 'pages', name: 'Pages', ...fields }, {
    turn: async (on) => { turned.push(on); }, settings: () => opened.push(true), toast: (m, bad) => told.push([m, !!bad]), ...given,
  });
  return { box, turned, told, opened, button: box && box.all().find((n) => n.tag === 'button') };
}

test('one that is off says why, and is turned on there', async () => {
  const p = panel({ off: 'Off until an admin turns it on.', switch: false });
  assert.match(p.box.text, /Off until an admin turns it on\./);
  assert.equal(p.button.text, 'Turn on');
  await p.button.on.click();
  assert.deepEqual([p.turned, p.told], [[true], [['Pages: on', false]]]);
});

test('one that is on is turned off there', async () => {
  const p = panel({ switch: true });
  assert.equal(p.button.text, 'Turn off');
  await p.button.on.click();
  assert.deepEqual(p.turned, [false]);
});

test("one offering a service says why, and opens where its services are switched", async () => {
  const p = panel({ off: 'An admin switched it off.' });
  assert.equal(p.button.text, 'Open Settings');
  await p.button.on.click();
  assert.deepEqual([p.turned, p.opened], [[], [true]]);
  assert.equal(panel({}).box, null, 'on: nothing to say');
});

test('someone who may not switch it is told it is off, with nothing to press', () => {
  const p = panel({ off: 'Off until an admin turns it on.' }, { turn: null });
  assert.match(p.box.text, /Off until/);
  assert.equal(p.button, undefined);
});

test('one refused is told', async (t) => {
  t.mock.method(console, 'error', () => {});
  const p = panel({ off: 'Off.', switch: false }, { turn: async () => { throw new Error('the store is down'); } });
  await p.button.on.click();
  assert.deepEqual(p.told, [['Not saved: the store is down', true]]);
});
