// Where a file came from, as an item's Files list says it: its
// `release` (`FileRelease`). Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { provenance } from '../lib/el.js';

test('a file says the release it came from, with what else is known', () => {
  assert.equal(
    provenance({
      name: 'Alpha.2002.1080p.WEB-DL',
      indexer: 'an-indexer',
      quality: 'WEB-DL 1080p',
      grabbed_at: '2026-12-04T21:03:00Z',
      imported_at: '2026-12-05T08:10:00+00:00',
    }),
    'from Alpha.2002.1080p.WEB-DL · an-indexer · WEB-DL 1080p · grabbed 2026-12-04 · imported 2026-12-05',
  );
  assert.equal(provenance({ name: 'Alpha.2002' }), 'from Alpha.2002');
});

test('no release, or one without a name, says nothing', () => {
  for (const r of [null, undefined, {}, { name: ' ' }, 'Alpha']) assert.equal(provenance(r), '', String(r));
});
