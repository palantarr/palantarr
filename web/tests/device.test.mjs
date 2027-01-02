// What this device is, inside the app: asked of the desktop app's own
// endpoint with its token; a phone, with none, is a client remembered here.
// Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { beginAgain, chooseDevice, readDevice, signInTo, startAgain, useLocal } from '../lib/device.js';

function app({ device } = {}) {
  const stored = new Map();
  const calls = [];
  globalThis.window = { __PALANTARR_SHELL__: { home: 'tauri://localhost/app.html', device }, __PALANTARR_ENV__: {} };
  globalThis.localStorage = { getItem: (k) => stored.get(k) ?? null, setItem: (k, v) => stored.set(k, v), removeItem: (k) => stored.delete(k) };
  globalThis.fetch = async (url, init) => {
    calls.push({ url, ...init });
    const body = init.body ? JSON.parse(init.body) : null;
    return new Response(JSON.stringify({ mode: body?.mode ?? null, offers: ['server', 'client'], local: body?.mode === 'server' ? 'http://127.0.0.1:5050' : null }));
  };
  return calls;
}

test('starting its server again, and beginning again, are asked of the app', async () => {
  const calls = app({ device: { url: 'http://127.0.0.1:7000', token: 't0ken' } });
  await startAgain();
  await beginAgain();
  assert.deepEqual(calls.map((c) => [c.method, c.url, c.headers['x-palantarr-device-token']]), [
    ['POST', 'http://127.0.0.1:7000/v1/device/start', 't0ken'],
    ['POST', 'http://127.0.0.1:7000/v1/device/begin-again', 't0ken'],
  ]);
});

test('the desktop app is asked, with its token', async () => {
  const calls = app({ device: { url: 'http://127.0.0.1:7000', token: 't0ken' } });
  const first = await readDevice();
  assert.deepEqual([first.mode, first.offers], [null, ['server', 'client']]);
  const chosen = await chooseDevice({ mode: 'server' });
  assert.equal(chosen.local, 'http://127.0.0.1:5050');
  assert.deepEqual(calls.map((c) => [c.method, c.url, c.headers['x-palantarr-device-token']]), [
    ['GET', 'http://127.0.0.1:7000/v1/device', 't0ken'],
    ['PUT', 'http://127.0.0.1:7000/v1/device', 't0ken'],
  ]);
  useLocal(chosen);
  assert.equal(window.__PALANTARR_ENV__.instanceUrl, 'http://127.0.0.1:5050', 'the API is the device\'s own server');
});

test('a phone is a client, its server remembered', async () => {
  const calls = app();
  assert.deepEqual(await readDevice(), { mode: null, server: null, profile: null, local: null, offers: ['client'], problem: null });
  await assert.rejects(chooseDevice({ mode: 'server' }));
  const chosen = await chooseDevice({ mode: 'client', server: 'https://palantarr.example', profile: 'reading' });
  assert.deepEqual([chosen.mode, chosen.server, chosen.profile], ['client', 'https://palantarr.example', 'reading']);
  assert.equal(calls.length, 0);
});

/** The app, answering each call with the next of `logins`. */
function signingIn(logins) {
  const calls = [];
  globalThis.window = { __PALANTARR_SHELL__: { device: { url: 'http://127.0.0.1:7000', token: 't0ken' } } };
  globalThis.fetch = async (url, init) => {
    calls.push([init.method, url]);
    return new Response(JSON.stringify({ login: logins.shift() }));
  };
  return calls;
}
const server = 'https://palantarr.example';
const waiting = { server, step: 'waiting', code: 'WDJB-MJHT', page: 'https://login.example/device', link: 'https://login.example/device' };

test('signing in shows the code until it is approved', async () => {
  const calls = signingIn([waiting, waiting, { server, step: 'signed_in' }]);
  const shown = [];
  assert.equal(await signInTo(`${server}/`, {}, (l) => { shown.push(l.code); }, 1), true);
  assert.deepEqual(shown, ['WDJB-MJHT', 'WDJB-MJHT']);
  assert.deepEqual(calls.map((c) => c.join(' ')), [
    'POST http://127.0.0.1:7000/v1/device/login', 'GET http://127.0.0.1:7000/v1/device', 'GET http://127.0.0.1:7000/v1/device',
  ]);
  signingIn([{ server, step: 'open' }]);
  assert.equal(await signInTo(server, {}, () => assert.fail('no login, nothing to show'), 1), true);
});

test('signing in says why it failed, and stops when nobody looks', async () => {
  signingIn([waiting, { server, step: 'failed', error: 'the code expired before it was approved' }]);
  await assert.rejects(signInTo(server, {}, () => {}, 1), /the code expired/);
  signingIn([{ server, step: 'not_offered' }]);
  await assert.rejects(signInTo(server, {}, () => assert.fail('nothing to approve'), 1), (e) => e.notOffered === true && /palantarr\.example/.test(e.message));
  signingIn([waiting, { server, step: 'failed', error: 'no' }]);
  await assert.rejects(signInTo(server, {}, () => {}, 1), (e) => !e.notOffered);
  signingIn([waiting, { ...waiting, server: 'https://other.example' }]);
  await assert.rejects(signInTo(server, {}, () => {}, 1), /another server/);
  const calls = signingIn([waiting]);
  assert.equal(await signInTo(server, {}, () => false, 1), false);
  assert.equal(calls.length, 1);
});
