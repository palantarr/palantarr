// A Home widget's parameters as the editor reads them: run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { defaultButtons, grouped, placeable } from '../lib/widget-params.js';

test('a widget with a required parameter and no default is not placed automatically', () => {
  assert.ok(placeable({ parameters: [{ id: 'n', required: false }] }));
  assert.ok(placeable({}));
  assert.ok(placeable({ parameters: [{ id: 'n', required: true, default: 5 }] }));
  assert.ok(!placeable({ parameters: [{ id: 'report', required: true }] }));
});

test('choices keep their order, under their groups', () => {
  const o = (value, group) => ({ value, label: value, group });
  assert.deepEqual(grouped([o('a', 'Saved'), o('b', 'Saved'), o('c', 'Built-in'), o('d')]), [
    ['Saved', [o('a', 'Saved'), o('b', 'Saved')]],
    ['Built-in', [o('c', 'Built-in')]],
    [null, [o('d')]],
  ]);
  assert.deepEqual(grouped(undefined), []);
});

test("the buttons widget's default is the first screens the user has", () => {
  const v = (plugin, id, extra = {}) => ({ plugin, id, label: `${plugin} ${id}`, section: 'main', ...extra });
  const views = [
    v('a', 'one'),
    v('b', 'hidden', { unlisted: true }),
    v('c', 'admin', { section: 'admin' }),
    v('d', 'two words'),
    v('e', 'store', { plugins_page: true }),
    v('f', 'three'),
    v('g', 'four'),
  ];
  assert.deepEqual(defaultButtons(views), [
    { label: 'a one', url: '#view?plugin=a&id=one', icon: '', tone: 'default' },
    { label: 'd two words', url: '#view?plugin=d&id=two%20words', icon: '', tone: 'default' },
    { label: 'f three', url: '#view?plugin=f&id=three', icon: '', tone: 'default' },
  ]);
  assert.deepEqual(defaultButtons(undefined), []);
});
