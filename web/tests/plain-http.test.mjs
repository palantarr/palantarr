// The app over plain http, by a server's name or address on a home network:
// there a browser leaves out what it offers "secure contexts" only.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, readFileSync, readdirSync } from 'node:fs';

import { HOST_HELPERS, copyText } from '../lib/el.js';
import { deviceId } from '../lib/viewers.js';

const web = new URL('../', import.meta.url);

/** Has `work` done with `globals` in place of the browser's. */
async function over(globals, work) {
  const before = Object.keys(globals).map((k) => [k, Object.getOwnPropertyDescriptor(globalThis, k)]);
  for (const [k, value] of Object.entries(globals)) Object.defineProperty(globalThis, k, { value, configurable: true, writable: true });
  try {
    return await work();
  } finally {
    for (const [k, had] of before) {
      if (had) Object.defineProperty(globalThis, k, had);
      else delete globalThis[k];
    }
  }
}

const realCrypto = globalThis.crypto;

test('a device gets an id of its own', async () => {
  const kept = new Map();
  const store = { getItem: (k) => kept.get(k) ?? null, setItem: (k, v) => kept.set(k, v) };
  const id = await over({ crypto: { getRandomValues: (b) => realCrypto.getRandomValues(b) } }, () => deviceId(store));
  assert.match(id, /^[0-9a-f]{32}$/);
  assert.equal(deviceId(store), id);
});

test('text is copied without the clipboard API, and a refusal is an error', async () => {
  const box = { style: {}, text: '', append(t) { this.text += t; }, select() { this.selected = this.text; }, remove() {} };
  const page = (allowed) => ({
    navigator: {},
    document: { createElement: () => box, body: { appendChild() {} }, execCommand: () => allowed },
  });
  await over(page(true), () => copyText('a link'));
  assert.equal(box.selected, 'a link');
  await assert.rejects(over(page(false), () => copyText('a link')), /didn't allow copying/);
  const refused = { clipboard: { writeText: async () => { throw new Error('NotAllowedError'); } } };
  await over({ ...page(true), navigator: refused }, () => copyText(' again'));
  assert.equal(box.selected, 'a linka link again', "a frame's clipboard API is refused it");
  assert.equal(HOST_HELPERS.copyText, copyText, "a plugin's screen has it too");
});

/** The scripts in `folder` (from web/), by their paths. (The invite's page,
 *  before any login, has no helper: it shows the link to copy by hand.) */
const scripts = (folder) => readdirSync(new URL(folder, web)).filter((f) => f.endsWith('.js')).map((f) => `${folder}${f}`);

test("nothing in the app or a plugin's screen takes a secure context for granted", () => {
  const screens = readdirSync(new URL('../plugins/', web)).map((p) => `../plugins/${p}/ui/`).filter((ui) => existsSync(new URL(ui, web)));
  const sources = ['app.js', ...['lib/', 'get/', ...screens].flatMap(scripts)];
  const found = sources.flatMap((path) => readFileSync(new URL(path, web), 'utf8').split('\n')
    .map((line, i) => [`${path}:${i + 1}`, line])
    .filter(([at, line]) => /crypto\.(randomUUID|subtle)|navigator\.clipboard/.test(line) && !/^\s*(\/\/|\*)/.test(line) && !at.startsWith('lib/el.js:'))
    .map(([at]) => at));
  assert.deepEqual(found, [], 'randomHex (lib/random.js) and copyText (lib/el.js) work over plain http');
});
