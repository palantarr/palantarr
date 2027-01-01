import { test } from 'node:test';
import assert from 'node:assert/strict';
import { resolved, viewReading } from '../lib/reading.js';

const VIEWS = [
  { plugin: 'finder', id: 'find', reads: ['library'] },
  { plugin: 'other-library', id: 'titles', by_media_type: true, reads: ['library'] },
];

test('the view reading the library is the one browsing it by media type, whichever plugin has it', () => {
  assert.equal(viewReading(VIEWS, 'library').plugin, 'other-library');
  assert.equal(viewReading(VIEWS, 'calendar'), undefined);
  assert.equal(viewReading(undefined, 'library'), undefined);
});

test('a link by what is read becomes one to that view, its other parameters kept', () => {
  assert.equal(resolved('#view?reads=library&type=movie', VIEWS), '#view?plugin=other-library&id=titles&type=movie');
  assert.equal(resolved('#view?reads=library&filter.genre=a%26b', VIEWS), '#view?plugin=other-library&id=titles&filter.genre=a%26b');
});

test('any other link is left as it is', () => {
  for (const hash of ['', '#home', '#view', '#plugins?reads=library', '#view?plugin=finder&id=find&reads=library', '#view?reads=calendar']) {
    assert.equal(resolved(hash, VIEWS), hash);
  }
});
