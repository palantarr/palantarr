// The managers' Copies screen (ui/copies.js), over a stand-in host.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { show } from '../../../crates/manager/ui/copies.js';

/** An element as the screen builds one: its text, its children, its click. */
function el(tag, attrs = {}, children = []) {
  const node = {
    tag, hidden: !!attrs.hidden, textContent: attrs.text || '', click: attrs.onclick, children: [].concat(children),
    replaceChildren(...c) { node.children = c; },
    addEventListener: (_, f) => { node.click = f; },
  };
  return node;
}
const all = (node) => [node, ...node.children.flatMap(all)];
const texts = (node) => all(node).map((n) => n.textContent).filter(Boolean);
const button = (node, text) => all(node).find((n) => n.tag === 'button' && n.textContent === text);

/** A screen for item 7 of `keeper`, whose calls `answer` answers. */
function screenOf(answer) {
  const said = [];
  const screen = el('div');
  screen.palantarr = {
    el, context: { plugin: 'keeper', item_id: '7' }, call: async (...asked) => answer(...asked),
    toast: (m) => said.push(m), bytes: (n) => `${n} B`,
    failed: (what, e, retry) => el('button', { text: `${what}: ${e.message}`, onclick: retry }),
  };
  return { screen, said };
}

test('a title with other copies lists them and has one chosen', async () => {
  let copies = [{ path: 'b.cue', with: ['b.bin'], size_bytes: 9 }];
  const chosen = [];
  const { screen, said } = screenOf((method, path, { query, body }) => {
    assert.equal(path, 'copies');
    if (method === 'GET') return assert.deepEqual(query, { id: '7' }) || { copies };
    chosen.push(body);
    copies = [{ path: 'a.chd' }];
    return { message: 'b.cue is the one opened now' };
  });
  await show(screen, 'keeper');
  const list = screen.children[1];
  assert.equal(list.hidden, true);
  button(screen, 'Copies').click();
  assert.equal(list.hidden, false);
  assert.ok(texts(screen).includes('b.cue') && texts(screen).includes('and 1 more file, 9 B'), texts(screen));
  await button(screen, 'Use this one').click();
  assert.deepEqual(chosen, [{ id: '7', path: 'b.cue' }]);
  assert.deepEqual(said, ['b.cue is the one opened now']);
  assert.ok(texts(screen).includes('a.chd') && !texts(screen).includes('b.cue'), 'the list read again');
});

test("one with none shows nothing, nor does another plugin's", async () => {
  const { screen } = screenOf(() => ({ copies: [] }));
  await show(screen, 'keeper');
  assert.deepEqual(screen.children, []);
  const other = screenOf(() => assert.fail('not asked'));
  await show(other.screen, 'another');
  assert.deepEqual(other.screen.children, []);
});

test('a failure is said, and tried again', async (t) => {
  t.mock.method(console, 'error', () => {});
  let down = true;
  const { screen } = screenOf(() => {
    if (down) throw new Error('no answer');
    return { copies: [{ path: 'b.chd' }] };
  });
  await show(screen, 'keeper');
  assert.deepEqual(texts(screen), ['Could not read its copies: no answer']);
  down = false;
  await screen.children[0].click();
  assert.ok(button(screen, 'Copies'));
  down = true;
  await button(screen, 'Use this one').click();
  assert.ok(texts(screen).includes('Could not use that copy: no answer'));
  assert.equal(button(screen, 'Use this one').disabled, false);
});
