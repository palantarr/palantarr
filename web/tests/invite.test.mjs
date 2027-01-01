// An invite: a link to a server and one of its frontends (lib/setup-find.js),
// and the page it opens in a browser (invite/).
// Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';

import { inviteLink, onlyHere, readAddress } from '../lib/setup-find.js';

const file = (name) => readFileSync(new URL(`../invite/${name}`, import.meta.url), 'utf8');

test('an_invite_holds_no_secret', () => {
  const link = new URL(inviteLink('https://pal.example.com', 'reading'));
  assert.equal(link.href, 'https://pal.example.com/invite/reading');
  assert.deepEqual([link.username, link.password, link.search, link.hash], ['', '', '', ''], 'the server and the frontend, and nothing else');
  // What it opens is the same file for every invite, and asks the server nothing.
  for (const name of readdirSync(new URL('../invite/', import.meta.url))) {
    assert.doesNotMatch(file(name), /\bfetch\(|XMLHttpRequest|\/api\/|document\.cookie|localStorage/, name);
  }
});

test('the app reads the invite it makes', () => {
  const { host, profile } = readAddress(inviteLink('https://pal.example.com:8443', 'big-screen'));
  assert.deepEqual([host, profile], ['pal.example.com:8443', 'big-screen']);
});

test('an invite from an address only this machine has says so', () => {
  assert.match(onlyHere('http://palantarr.localhost'), /only works on this machine/);
  assert.match(onlyHere('http://127.0.0.1:8080'), /only works on this machine/);
  assert.match(onlyHere('https://192.168.1.4'), /only works on your own network/);
  assert.match(onlyHere('http://pal.example.com'), /isn't encrypted/);
  assert.equal(onlyHere('https://pal.example.com'), null);
});

test("an invite's page needs nothing from behind the login", () => {
  const asked = [...file('index.html').matchAll(/(?:src|href)="([^"]+)"/g)].map((m) => m[1]).filter((u) => u !== '/' && u !== '/get/');
  assert.ok(asked.length >= 2 && asked.every((u) => u.startsWith('/invite/')), asked.join(' '));
  const imports = [...file('invite.js').matchAll(/from '([^']+)'/g)].map((m) => m[1]);
  assert.deepEqual(imports, ['./qr.js']);
  assert.doesNotMatch(file('qr.js'), /^import /m);
  assert.deepEqual(JSON.parse(file('server.json')), { service: 'palantarr-server' });
});

test("an invite's way in is a path, which a login brings them back to", () => {
  assert.match(file('invite.js'), /at\('here'\)\.href = `\/f\/\$\{profile\}\/`;/);
});
