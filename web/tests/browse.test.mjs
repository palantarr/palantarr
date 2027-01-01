// What the sidebar lists under a library: the values of the field its media
// type is browsed by.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { LISTED, browseField, browseLinks, browseShown, browseToggle, withBrowse } from '../lib/browse.js';

const VIEW = { plugin: 'library', id: 'library' };
const MOOD = { id: 'mood', label: 'Mood', kind: 'enum', options: [{ value: 'calm', label: 'Quiet', icon: 'data:image/png;base64,AA' }] };
const ZINE = { id: 'zine', name: 'Zines', fields: [MOOD, { id: 'year', label: 'Year', kind: 'number' }], browse_by: 'mood' };
const browse = (values, more = 0, field = 'mood') => ({ field, values: values.map(([value, total]) => ({ value, total })), more });

const params = (link) => Object.fromEntries(new URLSearchParams(link.href.split('?')[1]));

test('each value links to the library filtered to it, by name, as its option is labelled and drawn', () => {
  const links = browseLinks(VIEW, ZINE, browse([['wild & odd', 5], ['Calm', 2], ['part 10', 1], ['part 9', 1]]));
  assert.deepEqual(links.map((l) => [l.label, l.total]), [['part 9', 1], ['part 10', 1], ['Quiet', 2], ['wild & odd', 5]]);
  assert.deepEqual(params(links[3]), { plugin: 'library', id: 'library', type: 'zine', 'filter.mood': 'wild & odd' });
  assert.equal(params(links[2])['filter.mood'], 'Calm', "the value, not its option's label");
  assert.deepEqual([links[2].icon, links[3].icon], [MOOD.options[0].icon, null]);
});

/** `n` values, the most common first: v53 on 53 items, down to v1's one. */
const many = (n) => Array.from({ length: n }, (_, i) => [`v${n - i}`, n - i]);

test('the most common are listed until all are asked for, each time by name, with a button for the other', () => {
  const all = browse(many(53));
  const few = browseLinks(VIEW, ZINE, all);
  assert.deepEqual(few.map((l) => l.label), Array.from({ length: LISTED }, (_, i) => `v${53 - LISTED + 1 + i}`));
  assert.equal(browseToggle(all, false), 'All 53…');
  const every = browseLinks(VIEW, ZINE, all, true);
  assert.deepEqual([every.length, every[0].label, every.at(-1).label], [53, 'v1', 'v53']);
  assert.ok(every.every((l) => 'filter.mood' in params(l)), 'none goes anywhere but to its value');
  assert.equal(browseToggle(all, true), 'Show less');
});

test('there is no button where every value is listed already', () => {
  assert.equal(browseToggle(browse(many(LISTED)), false), null);
  assert.equal(browseToggle(undefined, false), null);
});

test('values past what the summary gives are a link at the end of all of them, to the library grouped by the field', () => {
  const some = browse(many(500), 1200);
  assert.equal(browseToggle(some, false), 'All 1,700…');
  assert.equal(browseLinks(VIEW, ZINE, some).length, LISTED);
  const last = browseLinks(VIEW, ZINE, some, true).at(-1);
  assert.equal(last.label, '1,200 more…');
  assert.deepEqual(params(last), { plugin: 'library', id: 'library', type: 'zine', group: 'mood' });
});

test('nothing is listed for a type browsed by nothing, by a field it lacks, or with values of another field', () => {
  const some = browse([['a', 1], ['b', 1]]);
  assert.deepEqual(browseLinks(VIEW, { ...ZINE, browse_by: undefined }, some), []);
  assert.deepEqual(browseLinks(VIEW, { ...ZINE, browse_by: 'gone' }, some), []);
  assert.deepEqual(browseLinks(VIEW, ZINE, browse([['1999', 1], ['2001', 1]], 0, 'year')), []);
  assert.deepEqual(browseLinks(VIEW, ZINE, undefined), []);
  assert.equal(browseField({ id: 'zine' }), null);
});

test('a user turns it off for one library, and on again', () => {
  assert.equal(browseShown(undefined, 'zine'), true);
  const off = withBrowse({ map: false }, 'zine', false);
  assert.deepEqual(off, { map: false, zine: false });
  assert.deepEqual([browseShown(off, 'zine'), browseShown(off, 'song')], [false, true]);
  assert.deepEqual(withBrowse(off, 'zine', true), { map: false });
});
