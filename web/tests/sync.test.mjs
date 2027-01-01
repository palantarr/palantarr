// Following a server: the status in a line, and a pass around a viewer
// only where the server follows another. Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { followedServer, forgetFollowing, syncLine, syncNow } from '../lib/sync.js';

const following = { following: 'http://palantarr.example:8080', last_tried: null, last_synced: null, pending: 0, error: null };

test('the status says what waits, when it was last in step, and why it stopped', () => {
  assert.equal(syncLine({ following: null }).text, '', 'a server following none says nothing');
  assert.deepEqual(syncLine(following), { tone: 'unknown', text: 'Keeping a copy of palantarr.example:8080: not yet in step, nothing waiting.' });
  const synced = syncLine({ ...following, last_synced: new Date().toISOString(), pending: 1 });
  assert.equal(synced.tone, 'green');
  assert.match(synced.text, /last in step just now, 1 change waiting to go\.$/);
  const stopped = syncLine({ ...following, pending: 2, error: 'palantarr.example unreachable' });
  assert.equal(stopped.tone, 'red');
  assert.match(stopped.text, /^Can't keep in step with palantarr.example:8080: palantarr.example unreachable\. 2 changes waiting/);
  const signedOut = syncLine({ ...following, pending: 1, error: 'palantarr.example wants a login', sign_in: true });
  assert.equal(signedOut.tone, 'red');
  assert.match(signedOut.text, /^Sign in to palantarr.example:8080 again\..*what's kept here stays\. 1 change waiting to go/);
});

test('a place the server refused is said, with why', () => {
  const place = { plugin: 'a', media_type: 'b', item_id: '1', error: 'HTTP 403: item is hidden by policy' };
  const synced = { ...following, last_synced: new Date().toISOString() };
  const one = syncLine({ ...synced, refused_places: [place] });
  assert.equal(one.tone, 'red');
  assert.match(one.text, /nothing waiting\. It didn't take where you got to in 1 item \(HTTP 403: item is hidden by policy\): that stays here\.$/);
  assert.match(syncLine({ ...synced, refused_places: [place, { ...place, item_id: '2' }] }).text, /in 2 items/);
  assert.equal(syncLine({ ...synced, refused_places: [] }).tone, 'green');
});

test('a place that gave way to one reached later is said, and as its item opens', async () => {
  const gave = { plugin: 'a', left: { media_type: 'b', item_id: '1', position: 0.624, finished: false }, stands: { position: 0.4, finished: false } };
  const synced = { ...following, last_synced: new Date().toISOString(), passed_places: [gave] };
  const line = syncLine(synced);
  assert.equal(line.tone, 'green');
  assert.match(line.text, /nothing waiting\. In 1 item you'd got further than the place reached last, which stands\.$/);

  forgetFollowing();
  const asked = { status: async () => following, now: async () => synced };
  const open = (of) => syncNow(() => {}, { ...asked, of });
  assert.equal(await open({ plugin: 'a', media_type: 'b', id: '1' }), 'It opens at 40%, the place reached last. You\'d got to 62% before, on this device or another.');
  assert.equal(await open({ plugin: 'a', media_type: 'b', id: '2' }), null, 'another item');
  assert.equal(await open(undefined), null, 'none opened');
  const said = async (left, stands) => syncNow(() => {}, {
    ...asked, of: { plugin: 'a', media_type: 'b', id: '1' },
    now: async () => ({ ...synced, passed_places: [{ ...gave, left: { ...gave.left, ...left }, stands }] }),
  });
  assert.match(await said({ finished: true }, { position: 0.1 }), /^It opens at 10%.*You'd finished it before/);
  assert.match(await said({ position: null }, {}), /^It opens at the place reached last\. You'd got elsewhere in it before/);
  forgetFollowing();
});

test('the server followed is asked for once, and again after it could not be read', async () => {
  forgetFollowing();
  let asked = 0;
  const answers = [() => { throw new Error('HTTP 500'); }, () => following];
  const status = async () => { asked += 1; return answers.shift()(); };
  assert.equal(await followedServer(status), null);
  assert.equal(await followedServer(status), 'http://palantarr.example:8080');
  assert.equal(await followedServer(status), 'http://palantarr.example:8080');
  assert.equal(asked, 2);
});

test('a pass runs around a viewer only where the server follows another', async () => {
  forgetFollowing();
  let asked = 0;
  let ran = 0;
  const none = { status: async () => { asked += 1; return { following: null }; }, now: async () => { ran += 1; return {}; } };
  assert.equal(await syncNow(undefined, none), null);
  assert.equal(await syncNow(undefined, none), null);
  assert.deepEqual([asked, ran], [1, 0], 'asked once, never run');

  forgetFollowing();
  const said = [];
  const offline = { status: async () => following, now: async () => ({ ...following, pending: 1, error: 'unreachable' }) };
  const told = await syncNow((s) => said.push(s), offline);
  assert.deepEqual(said, ['Syncing with your server…']);
  assert.match(told, /unreachable/, 'said, never stopping the viewer');

  const slow = { status: async () => following, now: () => new Promise(() => {}), ms: 5 };
  assert.match(await syncNow(undefined, slow), /background/, 'opens anyway, the pass carrying on');
  const broken = { status: async () => following, now: async () => { throw new Error('HTTP 500'); } };
  assert.equal(await syncNow(undefined, broken), "Couldn't sync: HTTP 500");
});
