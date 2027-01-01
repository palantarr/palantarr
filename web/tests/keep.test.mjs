// Keeping items offline: a kept line in words, and the list asked again
// only while a keeping is under way. Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { follow, keptActions, keptLine, keptTotal, mayKeep, underWay } from '../lib/keep.js';
import { anyRule, limitIn, networkLine, savedLine, tagsIn } from '../lib/keep-rules.js';

test('saving the rules says what is fetched again', () => {
  const off = { requested: false, tags: [], converted: false };
  assert.match(savedLine(off, { ...off, requested: true }), /followed at the next sync\.$/);
  assert.match(savedLine({}, off), /the rules are off/);
  assert.match(savedLine(off, { ...off, converted: true }), /fetched again/);
  assert.match(savedLine({ ...off, converted: true }, off), /fetched again/);
  assert.doesNotMatch(savedLine({}, off), /fetched again/, 'not said yet is not converted');
  const without = (...kinds) => ({ ...off, leave_out: kinds });
  assert.match(savedLine(without('copy'), without('copy', 'update')), /files this changes is fetched again/);
  assert.doesNotMatch(savedLine(without('copy', 'update'), without('Update', 'copy')), /fetched again/);
});

const film = { plugin: 'vault', media_type: 'film', item_id: '1', title: 'A Film', size_bytes: 1536, files: 1, kept_at: '2026-12-15T10:00:00Z', missing: [], progress: null };

test('a kept line says its size, how keeping goes, or what went', () => {
  assert.deepEqual(keptLine(film), { tone: 'green', text: 'Kept offline, 2 KiB' });
  const going = { ...film, kept_at: null, progress: { step: 'Fetching A Film.mkv', done_bytes: 512, total_bytes: 2048, error: null } };
  assert.deepEqual(keptLine(going), { tone: 'unknown', text: 'Fetching A Film.mkv… 512 B of 2 KiB (25%)' });
  const unsized = { ...going, progress: { ...going.progress, total_bytes: null } };
  assert.equal(keptLine(unsized).text, 'Fetching A Film.mkv… 512 B', 'no total said, none guessed');
  const failed = { ...going, progress: { ...going.progress, error: 'HTTP 403: item is hidden by policy' } };
  assert.deepEqual(keptLine(failed), { tone: 'red', text: "Couldn't keep it offline: HTTP 403: item is hidden by policy" });
  const gone = keptLine({ ...film, missing: ['A Film.mkv'] });
  assert.equal(gone.tone, 'red');
  assert.match(gone.text, /A Film\.mkv is gone: not available offline/);
});

test('one kept without all that opens it says so, and can be kept again', () => {
  const k = { ...film, needs_server: "Player: server.example: player's parts isn't approved yet" };
  assert.equal(keptLine(k).tone, 'amber');
  assert.match(keptLine(k).text, /only with the server in reach\. Player: server\.example: player's parts isn't approved yet$/);
  assert.deepEqual(keptActions(k).map(([label]) => label), ['Keep again', 'Remove']);
});

test('the total says how much of it is what opens the rest', () => {
  assert.equal(keptTotal({ total_bytes: 2048 }), 'Kept offline: 2 KiB');
  assert.equal(keptTotal({ total_bytes: 2048, openers_bytes: 512 }), 'Kept offline: 2 KiB, 512 B of it to open them');
});

test('keeping is offered only to one the server followed said may', () => {
  assert.ok(mayKeep({ permissions: ['browse', 'keep_offline'] }));
  assert.ok(!mayKeep({ permissions: ['browse', 'download_media'] }), 'downloading is another permission');
  assert.ok(!mayKeep({ permissions: [] }) && !mayKeep(null), 'not said yet: not offered');
});

test('the list is asked again only while a keeping is under way and it is shown', async () => {
  const going = { items: [{ ...film, progress: { step: 'Fetching', done_bytes: 0, total_bytes: null, error: null } }] };
  const done = { items: [film] };
  assert.ok(underWay(going) && !underWay(done) && !underWay({ items: [] }));
  const answers = [going, going, done];
  const shown = [];
  await new Promise((resolve) => {
    follow(async () => answers.shift(), (list) => { shown.push(list); if (list === done) resolve(); }, () => true, 1);
  });
  assert.equal(shown.length, 3, 'asked until it was kept');

  const hidden = [];
  follow(async () => going, (list) => hidden.push(list), () => false, 1);
  await new Promise((resolve) => { setTimeout(resolve, 20); });
  assert.equal(hidden.length, 1, 'not asked again once off screen');

  const errors = [];
  const quiet = console.error;
  console.error = () => {};
  try {
    follow(async () => { throw new Error('HTTP 500'); }, (list, err) => errors.push([list, err.message]), () => true, 1);
    while (!errors.length) await new Promise((resolve) => { setTimeout(resolve, 5); });
  } finally {
    console.error = quiet;
  }
  assert.deepEqual(errors, [[null, 'HTTP 500']], 'said, with what went wrong');
});

test('an out-of-date copy, and one a rule keeps, say so', () => {
  const stale = keptLine({ ...film, server_copy: 'changed' });
  assert.equal(stale.tone, 'amber');
  assert.match(stale.text, /^Out of date: .* plays until the new one is kept\.$/);
  assert.deepEqual(keptLine({ ...film, server_copy: 'unknown' }), keptLine(film), 'not known: nothing claimed');
  assert.equal(keptLine({ ...film, rule: 'you asked for it' }).text, 'Kept offline, 2 KiB, by your rules: you asked for it');
  const again = { ...film, server_copy: 'changed', progress: { step: 'Fetching A Film.mkv', done_bytes: 0, total_bytes: null, error: null } };
  assert.match(keptLine(again).text, /^The copy here plays while a new one is kept: Fetching/);
});

test('what can be done about a kept line never takes a playable copy by surprise', () => {
  const going = { step: 'Fetching', done_bytes: 0, total_bytes: null, error: null };
  const labels = (k) => keptActions({ ...film, ...k }).map(([label]) => label);
  assert.deepEqual(labels({}), ['Remove']);
  assert.deepEqual(labels({ rule: 'you asked for it' }), ['Always keep', 'Remove']);
  assert.deepEqual(labels({ server_copy: 'changed' }), ['Keep again', 'Remove']);
  assert.deepEqual(labels({ missing: ['A Film.mkv'] }), ['Keep again', 'Remove']);
  assert.deepEqual(labels({ kept_at: null, progress: going }), ['Cancel']);
  assert.deepEqual(labels({ progress: going }), [], 'cancelling would remove the copy here');
  assert.deepEqual(labels({ kept_at: null, progress: { ...going, error: 'no' } }), ['Retry', 'Dismiss']);
});

test('the rules read what was typed, and off keeps nothing', () => {
  assert.deepEqual(tagsIn(' holiday, To Watch,, HOLIDAY ,'), ['holiday', 'To Watch']);
  assert.equal(limitIn('1.5'), 1.5 * 2 ** 30);
  for (const bad of ['', '0', '-2', 'lots']) assert.equal(limitIn(bad), null, bad);
  assert.ok(!anyRule(null) && !anyRule({ requested: false, tags: [], limit_bytes: 1 }));
  assert.ok(anyRule({ requested: false, tags: ['holiday'] }));
  assert.match(networkLine(null), /doesn't say/, 'not known is not said to be unmetered');
  assert.match(networkLine(true), /the rules wait/);
});

test('settings ask on while a rule may start a keeping, an item does not', async () => {
  const quiet = { items: [], rules: { requested: true, tags: [] } };
  let asked = 0;
  const read = async () => { asked += 1; return quiet; };
  follow(read, () => {}, () => asked < 3, 1, 1);
  while (asked < 3) await new Promise((resolve) => { setTimeout(resolve, 5); });
  await new Promise((resolve) => { setTimeout(resolve, 20); });
  assert.equal(asked, 3);
  asked = 0;
  follow(read, () => {}, () => true, 1);
  await new Promise((resolve) => { setTimeout(resolve, 20); });
  assert.equal(asked, 1);
});
