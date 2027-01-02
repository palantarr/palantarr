// Inside the app: the window marks every page it opens, the server's own
// included. Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import * as shell from '../lib/api.js';

const { openHome, sameOriginServer } = shell;

function page(origin, { shell } = {}) {
  globalThis.location = new URL(origin + '/');
  globalThis.window = { __PALANTARR_SHELL__: shell, location: globalThis.location };
  globalThis.localStorage = { getItem: () => null, setItem() {}, removeItem() {} };
  globalThis.fetch = async (url) => {
    if (new URL(url, globalThis.location).origin !== origin || origin === 'tauri://localhost') throw new TypeError('no server here');
    return { ok: true, json: async () => ({ service: 'palantarr-server' }) };
  };
}

test("a server's own page inside the app has its server", async () => {
  page('http://palantarr.localhost', { shell: { home: 'tauri://localhost' } });
  assert.equal(await sameOriginServer(), true);
});

test("the app's own home has none", async () => {
  page('tauri://localhost', { shell: { home: 'tauri://localhost' } });
  assert.equal(await sameOriginServer(), false);
});

test('a browser on the web pod has its server', async () => {
  page('http://palantarr.localhost');
  assert.equal(await sameOriginServer(), true);
});

/** What opening the home at `hash` does from `at`, as a browser does it: an
 *  address that differs only after its # loads nothing by itself. */
function opened(at, hash) {
  const did = [];
  globalThis.window = { __PALANTARR_SHELL__: { home: 'http://tauri.localhost/' } };
  globalThis.location = { href: at, replace: (to) => did.push(['replace', String(to)]), reload: () => did.push(['reload']) };
  openHome(hash);
  return did;
}

test('the home opened from the home itself is loaded again', () => {
  assert.deepEqual(opened('http://tauri.localhost/#setup/done', '#home'), [['replace', 'http://tauri.localhost/#home'], ['reload']]);
  assert.deepEqual(opened('http://tauri.localhost/', '#f/reading'), [['replace', 'http://tauri.localhost/#f/reading'], ['reload']]);
});

test('the home opened from another address, or at no place in it, loads by itself', () => {
  assert.deepEqual(opened('http://tauri.localhost/?choose=1#setup/done', '#home'), [['replace', 'http://tauri.localhost/#home']]);
  assert.deepEqual(opened('http://tauri.localhost/#setup/server'), [['replace', 'http://tauri.localhost/']]);
});

test("a server's page is opened at a profile by its path: a login is never told what's after a #", () => {
  const at = (options) => {
    const went = [];
    globalThis.location = { assign: (to) => went.push(to) };
    shell.openServer('https://pal.example.com', options);
    return went[0];
  };
  assert.equal(at({ profile: 'reading' }), 'https://pal.example.com/f/reading/');
  assert.equal(at({ profile: 'reading', large: true }), 'https://pal.example.com/f/reading/?large=on');
  assert.equal(at({ large: true }), 'https://pal.example.com/?large=on');
  assert.equal(at({}), 'https://pal.example.com/');
  assert.equal(at({ large: true, trust: { unchecked: true } }), 'https://pal.example.com/?large=on&unchecked=on');
  assert.equal(at({ trust: {} }), 'https://pal.example.com/?unchecked=off', 'checked again: the mark goes');
});

test("a frontend's path becomes its place in the app, so its way to the full app works", () => {
  const became = (href) => {
    let now = href;
    globalThis.location = new URL(href);
    globalThis.history = { replaceState: (_state, _title, to) => { now = String(to); } };
    shell.frontendFromAddress();
    return now;
  };
  assert.equal(became('https://pal.example.com/f/Reading/?large=on'), 'https://pal.example.com/?large=on#f/reading');
  assert.equal(became('https://pal.example.com/f/reading'), 'https://pal.example.com/#f/reading');
  assert.equal(became('https://pal.example.com/f/reading/#home'), 'https://pal.example.com/#home');
  for (const other of ['https://pal.example.com/', 'https://pal.example.com/p/reading/', 'https://pal.example.com/f/a_b']) assert.equal(became(other), other);
});
