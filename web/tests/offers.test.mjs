// What a plugin offers for which media type, as the server reads its
// manifest; and the media types a view that takes one lists.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { offersFor, viewTypes } from '../lib/offers.js';

const shelf = {
  id: 'shelf',
  media_types: [{ id: 'book' }, { id: 'comic' }],
  offers: [{ capability: 'library' }, { capability: 'assets', media_types: ['book'] }],
};

test("an offer naming media types is for those; naming none, for the plugin's own", () => {
  assert.equal(offersFor(shelf, 'assets', 'book'), true);
  assert.equal(offersFor(shelf, 'assets', 'comic'), false);
  assert.equal(offersFor(shelf, 'library', 'comic'), true);
  assert.equal(offersFor(shelf, 'library', 'movie'), false);
  assert.equal(offersFor(shelf, 'search', 'book'), false);
});

test('a plugin of no media types offers for any', () => {
  assert.equal(offersFor({ offers: [{ capability: 'assets' }] }, 'assets', 'movie'), true);
  assert.equal(offersFor(undefined, 'assets', 'movie'), false);
});

test('a view lists a media type only where a plugin offers what it reads for it', () => {
  const types = [
    { id: 'movie', services: ['request', 'search'] },
    { id: 'book', services: ['library', 'request'] },
    { id: 'game' },
  ];
  assert.deepEqual(viewTypes({ reads: ['library'] }, types).map((t) => t.id), ['book']);
  assert.deepEqual(viewTypes({ reads: ['calendar'] }, types).map((t) => t.id), []);
  // One that says nothing of what it reads lists every type.
  assert.deepEqual(viewTypes({}, types).map((t) => t.id), ['movie', 'book', 'game']);
});

test('a plugin not set up offers nothing', () => {
  assert.equal(offersFor({ ...shelf, unconfigured: 'needs a URL' }, 'assets', 'book'), false);
});
