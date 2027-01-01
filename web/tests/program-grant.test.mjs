// Approving a plugin's program: run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { api } from '../lib/api.js';
import { appNote, approveFiles, downloadNote, filesNote, isPinned, unapprovable } from '../lib/program-grant.js';

const grant = (download) => ({ capability: 'runs.fetcher', consumer: 'p', download });

test("a program's download says what's fetched without a path: its source and size", () => {
  const note = downloadNote(grant({ url: 'https://tools.example/v1/fetcher.exe', size: 41166968, sha256: 'ab'.repeat(32) }));
  assert.equal(note, 'Or leave the path empty: palantarr fetches fetcher from https://tools.example/v1/fetcher.exe (39.3 MiB), checks its SHA-256 and keeps it');
});

test("a program in an archive says the member it unpacks from it", () => {
  const note = downloadNote(grant({ url: 'https://tools.example/v1/fetcher-1.tar.xz', size: 41166968, sha256: 'ab'.repeat(32), member: 'fetcher-1/bin/fetcher' }));
  assert.equal(note, 'Or leave the path empty: palantarr fetches https://tools.example/v1/fetcher-1.tar.xz (39.3 MiB), checks its SHA-256 and keeps fetcher-1/bin/fetcher from it');
});

test('a download of no declared size is said without one', () => {
  const note = downloadNote(grant({ url: 'https://tools.example/fetcher', sha256: 'ab'.repeat(32) }));
  assert.match(note, /from https:\/\/tools\.example\/fetcher, checks/);
});

test('a program and a file set have a control of their own, another approval none', () => {
  assert.deepEqual(['runs.fetcher', 'fetches.cores', 'http.fetch', 'hears.*'].map((capability) => isPinned({ capability })),
    [true, true, false, false]);
});

test('a program with no download for this machine says nothing of one', () => {
  assert.equal(downloadNote(grant(undefined)), '');
});

test('where the server runs no programs, it says why, and in the app how to run them on this device', () => {
  const g = grant(undefined);
  assert.equal(unapprovable(g, { launcher: false }, false), 'Only the desktop and Android apps run programs');
  assert.equal(unapprovable(g, { launcher: false }, true),
    'This server runs no programs: connect keeping a copy on this device to run them here');
  assert.equal(unapprovable(g, { launcher: true }, true), null);
});

test("on Android a program is the app it declares: approved as installed, its signer pinned", () => {
  const app = { ...grant(undefined), package: 'org.example.player' };
  assert.equal(unapprovable(app, { launcher: true, apps: true }, true), null);
  assert.equal(appNote(app), 'Approving pins org.example.player as installed: its signing certificate');
  assert.equal(unapprovable(grant(undefined), { launcher: true, apps: true }, true),
    'It declares no Android app: it runs on desktops only');
});

test('a file set is approved on any server: how many, their size and where from', () => {
  const set = { capability: 'fetches.cores', consumer: 'p', files: { count: 123, size: 140509184, from: ['cdn.example', 'files.example'] } };
  assert.equal(unapprovable(set, { launcher: false }, false), null);
  assert.equal(unapprovable(set, { launcher: true, apps: true }, true), null);
  assert.equal(filesNote(set),
    '123 files, 134.0 MiB in all, from cdn.example, files.example: palantarr fetches each when first needed and checks its SHA-256');
  assert.equal(filesNote({ ...set, files: { count: 1, size: 1024, from: ['files.example'], changed: true } }),
    'Changed since it was approved. 1 file, 1 KiB, from files.example: palantarr fetches it when first needed and checks its SHA-256');
});

test("opening asks only for its plugin's own files, not approved and never revoked, and approves each on yes", async () => {
  const files = { count: 1, size: 5, from: ['tools.example'] };
  const g = (consumer, capability, more) => ({ consumer, capability, files, effective_allowed: false, ...more });
  const grants = [
    g('p', 'fetches.cores', { reason: 'Plays it' }), g('p', 'fetches.newer', { approved: true, files: { ...files, changed: true } }),
    g('p', 'fetches.revoked', { approved: false }), g('p', 'fetches.has', { approved: true, effective_allowed: true }),
    g('q', 'fetches.others'), g('p', 'runs.program', { files: undefined }),
  ];
  const [asked, set] = [[], []];
  api.brokerGrants = async () => ({ grants });
  api.setBrokerGrant = async (...a) => { set.push(a); };
  await approveFiles('p', async (title, text, yes) => { asked.push([text.split('\n')[0], yes]); return true; });
  assert.deepEqual(asked, [['Plays it', 'Approve'], ['newer', 'Approve']]);
  assert.deepEqual(set, [['p', 'fetches.cores', true], ['p', 'fetches.newer', true]]);
  await assert.rejects(approveFiles('p', async () => false), /its download \(cores\) isn't approved/);
  assert.equal(set.length, 2, 'nothing approved on no');
});
