// The library's query terms (`<prefix>:<value>`), as the search box reads,
// writes and completes them: one parser, the demo's library page's too
// (web/lib/library-page.js). Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

globalThis.location = new URL('https://palantarr.example/');
const { queryTerms, termText, typedTerms, HOST_HELPERS } = await import('../lib/el.js');

const FIELDS = [
  { id: 'genre', label: 'Genres', kind: 'tags' },
  { id: 'author', label: 'Authors', kind: 'tags' },
  { id: 'tag', label: 'Tags', kind: 'tags' },
  { id: 'runtime', label: 'Runtime', kind: 'number', filter: false },
];

test('a declared filterable field\'s id before a colon is a term; the rest are words', () => {
  assert.deepEqual(queryTerms('dune Genre:horror author:"Ana Bell" Re:Zero', FIELDS), {
    terms: [{ field: 'genre', value: 'horror' }, { field: 'author', value: 'Ana Bell' }],
    words: ['dune', 'Re:Zero'],
  });
});

test('a term needs a value, and a field that can be filtered by', () => {
  assert.deepEqual(queryTerms('genre: runtime:90', FIELDS), { terms: [], words: ['genre:', 'runtime:90'] });
  assert.deepEqual(queryTerms('', FIELDS), { terms: [], words: [] });
  assert.deepEqual(queryTerms('genre:horror', []), { terms: [], words: ['genre:horror'] });
});

test('a term is written as the parser reads it back, quoted for spaces', () => {
  assert.equal(termText({ field: 'genre', value: 'horror' }), 'genre:horror');
  assert.equal(termText({ field: 'author', value: 'Ana Bell' }), 'author:"Ana Bell"');
  for (const value of ['Ana Bell', 'Science fiction', 'a:b', 'µCity', 'rainy\tday']) {
    assert.deepEqual(queryTerms(termText({ field: 'tag', value }), FIELDS).terms, [{ field: 'tag', value }], value);
  }
});

test('a quote can\'t be in a value: it\'s left out, never breaking the query', () => {
  assert.equal(termText({ field: 'tag', value: 'say "hi"' }), 'tag:"say hi"');
});

test('what\'s typed: whole terms (a space after them) are taken out, the word being typed is kept', () => {
  assert.deepEqual(typedTerms('dune genre:horror du', FIELDS), {
    terms: [{ field: 'genre', value: 'horror' }],
    rest: 'dune du',
    word: { prefix: null, rest: 'du', start: 5 },
  });
  assert.deepEqual(typedTerms('genre:horror ', FIELDS), { terms: [{ field: 'genre', value: 'horror' }], rest: '', word: null });
  assert.deepEqual(typedTerms('dune genre:horror ', FIELDS).rest, 'dune ');
});

test('a term still being typed stays as typed, its prefix and value so far its word', () => {
  assert.deepEqual(typedTerms('genre:hor', FIELDS), { terms: [], rest: 'genre:hor', word: { prefix: 'genre', rest: 'hor', start: 0 } });
  assert.deepEqual(typedTerms('dune author:"Ana B', FIELDS), { terms: [], rest: 'dune author:"Ana B', word: { prefix: 'author', rest: 'Ana B', start: 5 } });
  assert.deepEqual(typedTerms('gen', FIELDS).word, { prefix: null, rest: 'gen', start: 0 });
  assert.deepEqual(typedTerms('genre:', FIELDS).word, { prefix: 'genre', rest: '', start: 0 });
  assert.equal(typedTerms('', FIELDS).word, null);
});

test('the terms are every screen\'s, in a frame too', () => {
  for (const f of [queryTerms, termText, typedTerms]) assert.ok(Object.values(HOST_HELPERS).includes(f), f.name);
  assert.equal(typeof HOST_HELPERS.suggest, 'function');
});
