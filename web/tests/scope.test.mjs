// What a screen may reach is its parent's scope, or less: a fill under a
// book's scope has no call that returns a film's. Run with
// `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { makeScope } from '../lib/scope.js';

const fills = [
  { plugin: 'subs', id: 'subtitles', slot: 'item.panel', media_types: ['movie', 'series'] },
  { plugin: 'shelf', id: 'same-author', slot: 'item.panel', media_types: ['book'] },
  { plugin: 'asks', id: 'request', slot: 'item.action', media_types: ['*'] },
  { plugin: 'films', id: 'releases', slot: 'item.action', media_types: ['movie'] },
  { plugin: 'films', id: 'row', slot: 'item.row_action', media_types: ['movie'] },
  { plugin: 'shelf', id: 'wanted', slot: 'home.widget' },
];
const ids = (fs) => fs.map((f) => `${f.plugin}:${f.id}`);
const slots = ['item.panel', 'item.action', 'item.row_action', 'home.widget'];

test("a child of a book's scope reaches no film or series fill by any call it has", () => {
  const book = makeScope(fills).narrow(['book']);
  assert.equal(book.mediaType, 'book');
  const reached = (s) => slots.flatMap((slot) => ids(s.fills(slot)));
  assert.deepEqual(reached(book), ['shelf:same-author', 'asks:request'], 'not even a widget of no type');
  // Asking for a film's item, or widening, gets nothing more.
  assert.deepEqual(reached(book.forItem({ media_type: 'movie' })), []);
  assert.deepEqual(reached(book.narrow(['book', 'movie'])), reached(book));
  assert.deepEqual(reached(book.forItem({ media_type: 'book' })), reached(book));
  assert.deepEqual(Object.keys(book).sort(), ['fills', 'forItem', 'mediaType', 'mediaTypes', 'narrow']);
});

test("the app's root scope has every slot's fills but an item's only for an item", () => {
  const root = makeScope(fills);
  assert.equal(root.mediaType, null);
  assert.deepEqual(ids(root.fills('home.widget')), ['shelf:wanted']);
  assert.deepEqual(ids(root.fills('item.panel')), [], 'no item, no item fill');
  const film = root.forItem({ media_type: 'movie' });
  assert.equal(film.mediaType, 'movie');
  assert.deepEqual(ids(film.fills('item.panel')), ['subs:subtitles']);
  assert.deepEqual(ids(film.fills('item.action')), ['asks:request', 'films:releases']);
  const audiobook = root.forItem({ media_type: 'audiobook' });
  assert.deepEqual(ids(audiobook.fills('item.panel')), []);
  assert.deepEqual(ids(audiobook.fills('item.action')), ['asks:request']);
});

test("a tag's fills are in every scope: a tag is of no one type", () => {
  // As the server lists them: a fill not in an item.* slot has no media types.
  const tagFills = [{ plugin: 'asks', id: 'follow-tag', slot: 'tag.action' }];
  const root = makeScope(tagFills);
  assert.deepEqual(ids(root.fills('tag.action')), ['asks:follow-tag']);
  assert.deepEqual(ids(root.narrow(['book']).fills('tag.action')), ['asks:follow-tag']);
  assert.deepEqual(ids(root.forItem({ media_type: 'movie' }).fills('tag.action')), ['asks:follow-tag']);
});
