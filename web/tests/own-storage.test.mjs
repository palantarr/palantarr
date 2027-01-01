// Copies of a user's data in storage of their own, as they're told of them:
// run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { filledIn, toldOf, wentWell, wentWrong } from '../lib/own-storage.js';

const options = { when: 'soon', keep: 7, form: 'files' };
const before = (minutes) => new Date(Date.now() - minutes * 60000).toISOString();

test('how the copies went is said: the last, and that nothing changed since', () => {
  assert.equal(wentWell({ options }), 'No copy yet.');
  assert.match(wentWell({ options: { ...options, when: 'asked' } }), /Copy now/);
  const one = { options, copied_at: before(180), checked_at: before(180), files: 12, bytes: 2048 };
  assert.match(wentWell(one), /^Last copy 3h ago: 12 files, 2 KiB\.$/);
  assert.match(wentWell({ ...one, checked_at: before(60) }), /Nothing had changed 1h ago\.$/);
});

test('a failure says why, since when, and what to do', () => {
  assert.equal(wentWrong({}), null);
  const failure = { error: 'no route to the host', refused: false, since: before(90), at: before(5), next: before(-10) };
  assert.match(wentWrong({ failure }), /no route to the host\. Tried again by itself .* or press Copy now\.$/);
  assert.match(wentWrong({ failure: { ...failure, next: null } }), /Press Copy now to try again\.$/);
  assert.match(wentWrong({ failure: { ...failure, refused: true } }), /another sign-in with Change/);
});

test('what\'s told anywhere in the app: copies that don\'t arrive, before having none', () => {
  assert.equal(toldOf({ failing: [], uncopied: false }), null);
  assert.equal(toldOf({ failing: [], uncopied: true }).kind, 'uncopied');
  const told = toldOf({ failing: [{ label: 'WebDAV', since: before(1) }, { label: 'SFTP', since: before(1) }], uncopied: false });
  assert.equal(told.kind, 'failing');
  assert.match(told.text, /\(WebDAV and 1 more\)/);
});

test('a form sends what\'s filled in, and a secret that\'s kept isn\'t asked for again', () => {
  const fields = [
    { id: 'host', label: 'Address', kind: 'text', required: true },
    { id: 'port', label: 'Port', kind: 'number' },
    { id: 'key', label: 'Password', kind: 'secret', required: true },
  ];
  const read = (typed) => (f) => [typed[f.id] || '', false];
  assert.deepEqual(filledIn(fields, read({ host: ' nas ', port: '22', key: 'k' })), { values: { host: 'nas', port: 22, key: 'k' } });
  assert.deepEqual(filledIn(fields, read({ host: 'nas' })), { error: 'Password is needed' });
  assert.deepEqual(filledIn(fields, read({ host: 'nas' }), ['key']), { values: { host: 'nas' } });
  assert.deepEqual(filledIn(fields, read({ host: 'nas', port: 'x', key: 'k' })), { error: 'Port must be a number' });
});
