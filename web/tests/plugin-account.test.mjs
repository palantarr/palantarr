// Whose a plugin's upstream account is. Run with
// `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { accountPanel, accountSays } from '../lib/plugin-account.js';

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

/** The panel for `account`, what was saved, and what was told. */
function panel(account, save) {
  const [saved, told] = [[], []];
  const box = accountPanel('Shelf', account, {
    save: save || (async (user) => { saved.push(user); return { account: { user, everyones: false } }; }),
    me: 'ada@example.com', suggested: Promise.resolve(['bo@example.com']), toast: (m, bad) => told.push([m, !!bad]),
  });
  const press = (text) => box.all().find((n) => n.tag === 'button' && n.text === text).on.click();
  return { box, saved, told, press, input: () => box.all().find((n) => n.tag === 'input') };
}

test("an account that's nobody's says nothing goes to or from it", () => {
  assert.match(accountSays('Shelf', { user: null, everyones: false }), /^Nobody's: no one sees .* in Shelf, or saves places to it, until/);
  assert.equal(panel({ user: null, everyones: false }).box.all().some((n) => /\bnotice\b/.test(n.className)), true);
});

test('with no login there is nobody to choose', () => {
  const { box } = panel({ user: null, everyones: true });
  assert.match(box.text, /no login here/);
  assert.equal(box.all().some((n) => n.tag === 'input' || n.tag === 'button'), false);
});

test("it's the admin's, someone's or nobody's, by name", async () => {
  const p = panel({ user: null, everyones: false });
  await p.press("It's mine");
  assert.match(p.box.text, /Only ada@example.com sees/);
  p.input().value = ' bo@example.com ';
  await p.press('Save whose it is');
  assert.equal(p.input().value, 'bo@example.com');
  await p.press("It's nobody's");
  assert.deepEqual(p.saved, ['ada@example.com', 'bo@example.com', null]);
});

test('one refused is told, and stays as typed', async (t) => {
  t.mock.method(console, 'error', () => {});
  const p = panel({ user: null, everyones: false }, async () => { throw new Error('no user bob'); });
  p.input().value = 'bob';
  await p.press('Save whose it is');
  assert.deepEqual(p.told, [['Not saved: no user bob', true]]);
  assert.equal(p.input().value, 'bob');
});
